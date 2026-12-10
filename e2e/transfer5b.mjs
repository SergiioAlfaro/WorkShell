#!/usr/bin/env node
// End-to-end test of Phase 5b: SCP-only mode, settings, interrupted transfers
// after the application is killed, and 3 simultaneous transfers to 2 servers.
// Usage: xvfb-run -a node e2e/transfer5b.mjs [path-to-binary]

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const root = mkdtempSync(join(tmpdir(), "sshm-e2e-5b-"));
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
const TAG = Date.now() % 1_000_000;

let s;

// ----- local fixture -------------------------------------------------------
const work = join(root, "work");
mkdirSync(join(work, "dl"), { recursive: true });
writeFileSync(join(work, `scp-note-${TAG}.txt`), "sent with scp ✓\n");
const BIG = 1536 * 1024 * 1024;
for (const n of ["a", "b", "c"]) writeFileSync(join(work, `par-${TAG}-${n}.bin`), Buffer.alloc(BIG, n.charCodeAt(0)));

const names = (side) =>
  s.exec(`return [...document.querySelectorAll('[data-file-list="${side}"] [role=option]')].map((e) => e.dataset.name);`);
async function waitNames(side, pred, timeout = 15_000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    if (pred(await names(side))) return true;
    await sleep(200);
  }
  return false;
}
async function goTo(side, path) {
  await s.click(await s.css(`[data-panel="${side}"] [data-path-bar]`));
  const input = await s.css(`[data-panel="${side}"] input[aria-label="Path"]`);
  await s.exec(`document.querySelector('[data-panel="${side}"] input[aria-label="Path"]').select()`);
  await s.type(input, path + "");
}
async function clickRow(side, name, ctrl = false) {
  await s.exec(
    `const r = document.querySelector('[data-file-list="${side}"] [data-name="' + arguments[0] + '"]');
     r.dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: arguments[1] }));`,
    [name, ctrl],
  );
}
const rows = () =>
  s.exec(`return [...document.querySelectorAll('[data-transfer-id]')].map((r) => ({ id: r.dataset.transferId, state: r.dataset.transferState, text: r.textContent }));`);
async function waitRows(pred, timeout = 60_000) {
  const end = Date.now() + timeout;
  let last = [];
  while (Date.now() < end) {
    last = await rows();
    if (pred(last)) return last;
    await sleep(200);
  }
  console.log("    (queue:", JSON.stringify(last.map((r) => r.state)), ")");
  for (const r of last.filter((x) => x.state === "failed")) console.log("    (failed:", r.text.slice(0, 200), ")");
  return null;
}
async function chooseServer(label) {
  await s.click(await s.xpath(`//select[@data-server-select]/option[normalize-space()='${label}']`));
  for (let i = 0; i < 40; i++) {
    if (await s.hasText("Accept and remember", 200)) {
      await s.click(await s.button("Accept and remember"));
      break;
    }
    if (await s.exec("return !!document.querySelector('[data-panel=remote] [data-path-bar], [data-scp-mode]')")) break;
    await sleep(250);
  }
  await s.css("[data-panel=remote] [data-path-bar], [data-scp-mode]", 20_000);
}
async function unlockAndOpenTransfers() {
  await s.type(await s.css("input[type=password]", 20_000), PASSWORD);
  await s.click(await s.button("Unlock"));
  await s.css("a[href='#/transfer']", 20_000);
  await s.click(await s.css("a[href='#/transfer']"));
}

async function main() {
  console.log(`App: ${APP}\nData: ${root}`);
  await waitDriver();
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1400, height: 900 });

  console.log("0. Set up");
  await s.click(await s.button("Continue"));
  await s.click(await s.button("Continue"));
  const [p1, p2] = await s.all("input[type=password]");
  await s.type(p1, PASSWORD);
  await s.type(p2, PASSWORD);
  await s.click(await s.css("input[type=checkbox]"));
  await s.click(await s.button("Create and continue"));
  check(await s.hasText("Create your first connection", 20_000), "vault created");
  const conn = (name, port) => ({
    id: null,
    input: {
      name, host: "127.0.0.1", port, username: "alice", description: "", groupId: null,
      authMethods: ["password"], keyPath: null, password: { action: "set", value: "alice-test-password" },
      passphrase: { action: "keep" }, jumpConnectionId: null, transferProtocol: "sftp",
      options: { connectTimeoutSecs: 15, keepaliveSecs: 30, compression: false, legacyAlgorithms: false }, isFavorite: false,
    },
  });
  await s.invoke("connection_save", conn("scp-only", 2203));
  await s.invoke("connection_save", conn("web-a", 2201));
  await s.invoke("connection_save", conn("web-b", 2202));
  await s.exec("location.reload()");
  await s.css("a[href='#/transfer']", 20_000);

  console.log("1. SCP-only mode on a server without SFTP");
  await s.click(await s.css("a[href='#/transfer']"));
  await goTo("local", work);
  await waitNames("local", (n) => n.includes(`scp-note-${TAG}.txt`));
  await chooseServer("scp-only (alice@127.0.0.1)");
  check(await s.hasText("SCP-only mode", 5000), "panel switches to SCP-only mode");
  const dest = await s.exec("return document.querySelector('[data-scp-destination]').value");
  check(dest === "/home/alice", `upload destination defaults to the login folder (${dest})`);
  await clickRow("local", `scp-note-${TAG}.txt`);
  await s.click(await s.css("button[aria-label='Upload to scp-only']"));
  const up = await waitRows((r) => r[0] && ["completed", "partial", "failed"].includes(r[0].state));
  check(up?.[0].state === "completed" && /SCP/.test(up[0].text), "upload over SCP completed (SCP badge)");
  await s.shot("p5b-01-scp-mode");
  await goTo("local", join(work, "dl"));
  await s.type(await s.css("[data-scp-paths]"), `/home/alice/scp-note-${TAG}.txt`);
  await s.click(await s.css("button[aria-label='Download from scp-only']"));
  const down = await waitRows((r) => r.length >= 2 && ["completed", "partial", "failed"].includes(r[0].state));
  check(down?.[0].state === "completed", "download of a typed path over SCP");
  const got = join(work, "dl", `scp-note-${TAG}.txt`);
  check(existsSync(got) && readFileSync(got, "utf8") === "sent with scp ✓\n", "content identical");

  console.log("2. Settings: one transfer at a time");
  await s.click(await s.css("a[href='#/settings']"));
  await s.click(await s.xpath("//select[@data-setting='transfersMaxParallel']/option[normalize-space()='1']"));
  await sleep(500);
  const saved = await s.invoke("settings_get");
  check(saved.transfersMaxParallel === 1, "limit saved");

  console.log("3. Closing the app with transfers running: they come back «interrupted»");
  await s.click(await s.css("a[href='#/transfer']"));
  await goTo("local", work);
  await waitNames("local", (n) => n.includes(`par-${TAG}-a.bin`));
  await chooseServer("web-a (alice@127.0.0.1)");
  for (const n of ["a", "b"]) await clickRow("local", `par-${TAG}-${n}.bin`, n !== "a");
  await s.click(await s.css("button[aria-label='Upload to web-a']"));
  // One selection = one transfer: queue another one.
  await clickRow("local", `par-${TAG}-c.bin`);
  await s.click(await s.css("button[aria-label='Upload to web-a']"));
  const before = await waitRows((r) => r.some((x) => x.state === "running") && r.some((x) => x.state === "queued"), 20_000);
  check(!!before, "with limit 1, one runs and the next waits");
  await sleep(600);
  execFileSync("pkill", ["-KILL", "-f", APP]);
  await s.end().catch(() => undefined);
  await sleep(1000);
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1400, height: 900 });
  await unlockAndOpenTransfers();
  const after = await waitRows((r) => r.filter((x) => x.state === "interrupted").length >= 2, 15_000);
  check(!!after, "both unfinished transfers are listed as interrupted");
  check((after ?? []).length === 4, `no transfer disappeared (${(after ?? []).length})`);
  await s.shot("p5b-02-interrupted");
  const interrupted = after.filter((x) => x.state === "interrupted").map((x) => x.id);
  for (const id of interrupted) {
    await s.exec(`document.querySelector('[data-transfer-id="${id}"] button[aria-label="Resume"]').click()`);
    await sleep(1500);
  }
  console.log("    (toasts:", JSON.stringify(await s.exec("return [...document.querySelectorAll('[role=status], [role=alert]')].map((t) => t.textContent)")), ")");
  const resumed = await waitRows((r) => r.filter((x) => x.state === "completed").length >= 4, 120_000);
  check(!!resumed, "resumed transfers complete (session reopened by themselves)");
  await chooseServer("web-a (alice@127.0.0.1)");
  const conns = await s.invoke("connections_list");
  const webA = conns.find((c) => c.name === "web-a");
  const sessA = (await s.invoke("sessions_list")).find((x) => x.connectionId === webA.id && x.state === "connected");
  if (sessA) {
    await s.invoke("remote_open", { sessionId: sessA.id, adoptSession: false });
    const listing = await s.invoke("remote_list", { sessionId: sessA.id, path: "/home/alice" });
    const left = listing.entries.filter((e) => e.name.includes(`par-${TAG}`) && e.name.includes(".sshm-"));
    check(left.length === 0, `no temporary files left on the server (${left.map((e) => e.name).join(", ")})`);
    const sizes = listing.entries.filter((e) => /^par-/.test(e.name) && e.name.includes(String(TAG))).map((e) => e.size);
    check(sizes.length === 3 && sizes.every((x) => x === BIG), "the three files are complete on the server");
  } else {
    check(false, "web-a session available to verify");
  }

  console.log("4. Three at once to two servers, with speed and ETA");
  await s.click(await s.css("a[href='#/settings']"));
  await s.click(await s.xpath("//select[@data-setting='transfersMaxParallel']/option[normalize-space()='3']"));
  await sleep(300);
  await s.click(await s.css("a[href='#/transfer']"));
  await s.css("[data-transfer-queue]");
  const known = new Set((await rows()).map((r) => r.id));
  const fresh = (r) => r.filter((x) => !known.has(x.id));
  await goTo("local", work);
  await waitNames("local", (n) => n.includes(`par-${TAG}-c.bin`));
  await chooseServer("web-a (alice@127.0.0.1)");
  await goTo("remote", "/var/tmp");
  await waitNames("remote", () => true, 2000);
  await clickRow("local", `par-${TAG}-a.bin`);
  await s.click(await s.css("button[aria-label='Upload to web-a']"));
  await clickRow("local", `par-${TAG}-b.bin`);
  await s.click(await s.css("button[aria-label='Upload to web-a']"));
  await chooseServer("web-b (alice@127.0.0.1)");
  await clickRow("local", `par-${TAG}-c.bin`);
  await s.click(await s.css("button[aria-label='Upload to web-b']"));
  const three = await waitRows((all) => {
    const r = fresh(all);
    return r.length === 3 && r.every((x) => x.state === "running") && r.every((x) => /\/s/.test(x.text) && /left/.test(x.text));
  }, 30_000);
  check(!!three, "3 transfers in progress at once, each with speed and time left");
  if (three) {
    const r = fresh(three);
    check(r.some((x) => /web-a/.test(x.text)) && r.some((x) => /web-b/.test(x.text)), "to two different servers");
    await s.shot("p5b-03-three-parallel");
  }
  const finished = await waitRows((all) => fresh(all).length === 3 && fresh(all).every((x) => x.state === "completed"), 180_000);
  check(!!finished, "all three completed");
  // Clean up on the servers (4.5 GB each). The transfer sessions close with
  // their last transfer, so open one per server for the clean-up.
  for (const c of await s.invoke("connections_list")) {
    if (!/^web-/.test(c.name)) continue;
    let sess = (await s.invoke("sessions_list")).find((x) => x.connectionId === c.id && x.state === "connected");
    if (!sess) {
      const opened = await s.invoke("session_open", { connectionId: c.id, confirmRetry: false }).catch(() => null);
      for (let i = 0; opened && i < 100 && !sess; i++) {
        await sleep(150);
        sess = (await s.invoke("sessions_list")).find((x) => x.id === opened.id && x.state === "connected");
      }
    }
    if (!sess) {
      console.log(`    (clean-up: no session for ${c.name}; remove par-${TAG}-*.bin by hand)`);
      continue;
    }
    await s.invoke("remote_open", { sessionId: sess.id, adoptSession: false }).catch(() => undefined);
    for (const n of ["a", "b", "c"]) {
      for (const d of ["/var/tmp", "/home/alice"]) {
        await s.invoke("remote_delete", { sessionId: sess.id, paths: [`${d}/par-${TAG}-${n}.bin`], confirmName: null }).catch((e) => {
          if (!/FS_NOT_FOUND/.test(String(e))) console.log(`    (clean-up ${c.name}:${d}: ${e})`);
        });
      }
    }
  }
  await s.end();
  // Large local fixtures.
  for (const n of ["a", "b", "c"]) writeFileSync(join(work, `par-${TAG}-${n}.bin`), "");
}

main()
  .catch(async (e) => {
    console.error(e);
    await s?.shot("p5b-error").catch(() => undefined);
    process.exitCode = 1;
  })
  .finally(() => {
    const f = failures();
    console.log(f ? `\n${f} check(s) failed` : "\nAll checks passed");
    if (f) process.exitCode = 1;
    process.exit();
  });
