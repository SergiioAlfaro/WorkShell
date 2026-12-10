#!/usr/bin/env node
// Startup and memory measurements (RNF-10, RNF-12, RNF-13).
// Usage: xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/perf.mjs [binary]
// Needs the OpenSSH test servers. Prints a JSON summary and writes it to
// $SSHM_E2E_SHOTS/perf.json. Startup is measured from launching the app
// through tauri-driver to the unlock screen being shown, so it includes the
// WebDriver start-up (an upper bound for a normal launch).

import { mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const root = mkdtempSync(join(tmpdir(), "sshm-e2e-perf-"));
const env = {
  ...process.env,
  SSHM_DATA_DIR: join(root, "data"),
  SSHM_STATE_DIR: join(root, "state"),
  SSHM_CACHE_DIR: join(root, "cache"),
  LANGUAGE: "en",
  LANG: "en_US.UTF-8",
  SSH_AUTH_SOCK: "",
};
const { check, failures } = setup({ app: APP, shots: SHOTS, env });
let s;

/** PSS and RSS (MiB) of the app and its WebKit processes. */
export function memory() {
  const out = { pss: 0, rss: 0, processes: {} };
  for (const pid of readdirSync("/proc").filter((p) => /^\d+$/.test(p))) {
    try {
      const comm = readFileSync(`/proc/${pid}/comm`, "utf8").trim();
      if (!/^(workshell|WebKitWebProces|WebKitNetworkPr|WebKitGPUProces)/.test(comm)) continue;
      let pss, rss;
      try {
        const roll = readFileSync(`/proc/${pid}/smaps_rollup`, "utf8");
        pss = Number(/^Pss:\s+(\d+)/m.exec(roll)?.[1] ?? 0) / 1024;
        rss = Number(/^Rss:\s+(\d+)/m.exec(roll)?.[1] ?? 0) / 1024;
      } catch {
        // The app is not dumpable (hardening), so its smaps cannot be read:
        // count its RSS (an upper bound of its PSS).
        const st = readFileSync(`/proc/${pid}/status`, "utf8");
        rss = Number(/^VmRSS:\s+(\d+)/m.exec(st)?.[1] ?? 0) / 1024;
        pss = rss;
      }
      out.pss += pss;
      out.rss += rss;
      out.processes[comm] = Math.round((out.processes[comm] ?? 0) + pss);
    } catch {
      /* gone */
    }
  }
  out.pss = Math.round(out.pss);
  out.rss = Math.round(out.rss);
  return out;
}

/**
 * Lets the page go idle, then measures. With SSHM_PERF_HOLD=seconds it
 * prints "MEASURE <name>" and waits, so that an outside tool with access to
 * every process (the app is not dumpable, so its own user cannot read its
 * smaps) can measure PSS exactly at that point (scripts/measure-memory.sh).
 */
async function settle(ms, name) {
  await sleep(ms);
  const m = memory();
  if (process.env.SSHM_PERF_HOLD) {
    console.log(`MEASURE ${name}`);
    await sleep(Number(process.env.SSHM_PERF_HOLD) * 1000);
  }
  return m;
}

async function startToUnlockScreen() {
  const t0 = Date.now();
  s = await Session.start(APP, SHOTS);
  await s.css("input[type=password]", 30_000);
  return Date.now() - t0;
}

async function main() {
  const result = {};
  console.log(`App: ${APP}\nData: ${root}`);
  await waitDriver();
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1280, height: 820 });
  await s.click(await s.button("Continue"));
  await s.click(await s.button("Continue"));
  const [p1, p2] = await s.all("input[type=password]");
  await s.type(p1, PASSWORD);
  await s.type(p2, PASSWORD);
  await s.click(await s.css("input[type=checkbox]"));
  await s.click(await s.button("Create and continue"));
  check(await s.hasText("Create your first connection", 20_000), "vault created");
  for (const [name, port] of [["deb", 2201], ["ubu", 2202]]) {
    await s.invoke("connection_save", {
      id: null,
      input: {
        name, host: "127.0.0.1", port, username: "alice", description: "", groupId: null,
        authMethods: ["password"], keyPath: null, password: { action: "set", value: "alice-test-password" },
        passphrase: { action: "keep" }, jumpConnectionId: null, transferProtocol: "sftp",
        options: { connectTimeoutSecs: 15, keepaliveSecs: 30, compression: false, legacyAlgorithms: false }, isFavorite: false,
      },
    });
  }
  await s.end();

  console.log("1. Start-up to the unlock screen (3 launches)");
  const starts = [];
  for (let i = 0; i < 3; i++) {
    starts.push(await startToUnlockScreen());
    if (i < 2) await s.end();
    await sleep(1000);
  }
  starts.sort((a, b) => a - b);
  result.startupMs = { runs: starts, median: starts[1] };
  check(starts[1] < 2000, `start-up median ${starts[1]} ms (runs ${starts.join(", ")}; includes WebDriver)`);

  console.log("2. Unlock time and idle memory");
  await s.setWindowRect({ width: 1280, height: 820 });
  await s.type(await s.css("input[type=password]"), PASSWORD);
  const tu = Date.now();
  await s.click(await s.button("Unlock"));
  await s.css("a[href='#/connections']", 20_000);
  result.unlockMs = Date.now() - tu;
  console.log(`    unlock: ${result.unlockMs} ms (Argon2id and the first screen)`);
  result.idle = await settle(15_000, "idle");
  console.log(`    idle: PSS ${result.idle.pss} MiB, RSS ${result.idle.rss} MiB ${JSON.stringify(result.idle.processes)}`);
  check(result.idle.pss < 280, `idle, unlocked, no sessions: ${result.idle.pss} MiB PSS (< 280, RNF-12)`);
  if (process.env.SSHM_PERF_IDLE_ONLY) {
    console.log(JSON.stringify(result));
    return;
  }

  console.log("3. Five terminals and one transfer");
  const conns = await s.invoke("connections_list");
  for (let i = 0; i < 5; i++) {
    const c = conns[i % conns.length];
    await s.exec(`location.hash = '#/connections?id=' + arguments[0];`, [c.id]);
    await s.click(await s.button("Open terminal"));
    const end = Date.now() + 20_000;
    let ok = false;
    while (Date.now() < end && !ok) {
      for (const b of await s.all("[role=dialog] button")) if ((await s.text(b)) === "Accept and remember") await s.click(b);
      ok = await s.exec(`return document.querySelectorAll('[data-terminal-status=running]').length >= ${i + 1}`);
      await sleep(200);
    }
    check(ok, `terminal ${i + 1} running`);
  }
  // Some output in each terminal, as in normal use.
  for (const t of await s.invoke("terminals_list")) {
    await s.invoke("terminal_input", { id: t.id, data: "ls -la /usr/bin | head -200; seq 1 2000\r", binary: false });
  }
  const sessions = (await s.invoke("sessions_list")).filter((x) => x.state === "connected");
  const tr = await s.invoke("transfer_start", {
    sessionId: sessions[0].id,
    direction: "download",
    sources: ["/usr/lib/x86_64-linux-gnu/libc.so.6"],
    destination: join(root, "dl"),
  }).catch(async () => s.invoke("transfer_start", { sessionId: sessions[0].id, direction: "download", sources: ["/etc/services"], destination: root }));
  result.busy = await settle(10_000, "busy");
  console.log(`    5 terminals + transfer ${tr?.state ?? ""}: PSS ${result.busy.pss} MiB, RSS ${result.busy.rss} MiB ${JSON.stringify(result.busy.processes)}`);
  check(result.busy.pss < 350, `5 terminals and a transfer: ${result.busy.pss} MiB PSS (< 350)`);
  await s.click(await s.css("a[href='#/']"));
  result.busyDashboard = await settle(10_000, "busy-dashboard");
  console.log(`    same, on the Dashboard: PSS ${result.busyDashboard.pss} MiB`);

  writeFileSync(join(SHOTS, "perf.json"), JSON.stringify(result, null, 1));
  console.log(JSON.stringify(result));
  await s.end();
}

main()
  .catch(async (e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => {
    const f = failures();
    console.log(f ? `\n${f} check(s) failed` : "\nAll checks passed");
    if (f) process.exitCode = 1;
    process.exit();
  });
