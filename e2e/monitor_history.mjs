#!/usr/bin/env node
// End-to-end test of Phase 6: Remote Monitor (cards, unavailable metrics,
// pausing) and History (search, filters, sorting, detail, export, clearing,
// command history).
// Usage: xvfb-run -a node e2e/monitor_history.mjs [path-to-binary]
//
// Before running, the monitor-lab test server must have `df` removed
// (scripts/e2e-monitor-prepare.sh does it and restores it afterwards). The
// times when sampling must be paused are written to
// $SSHM_E2E_SHOTS/p6-pause-windows.json so the exec requests logged by the
// server in those windows can be counted (they must be 0).

import { mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const root = mkdtempSync(join(tmpdir(), "sshm-e2e-p6-"));
const EXPORTS = join(root, "exports");
mkdirSync(EXPORTS, { recursive: true });
const env = {
  ...process.env,
  SSHM_DATA_DIR: join(root, "data"),
  SSHM_STATE_DIR: join(root, "state"),
  SSHM_CACHE_DIR: join(root, "cache"),
  SSHM_E2E_EXPORT_DIR: EXPORTS,
  LANGUAGE: "en",
  LANG: "en_US.UTF-8",
  SSH_AUTH_SOCK: "",
};
const { check, failures } = setup({ app: APP, shots: SHOTS, env });
const TAG = Date.now() % 1_000_000;
let s;

async function until(fn, timeout = 20_000, step = 250) {
  const end = Date.now() + timeout;
  let v;
  while (Date.now() < end) {
    v = await fn();
    if (v) return v;
    await sleep(step);
  }
  return v;
}

const cards = () =>
  s.exec(`return [...document.querySelectorAll('[data-monitor-card]')].map((c) => ({
    id: c.dataset.monitorCard,
    name: c.querySelector('h2').textContent,
    stale: c.dataset.stale,
    system: c.querySelector('[data-monitor-system]')?.textContent ?? '',
    metrics: Object.fromEntries([...c.querySelectorAll('[data-metric]')].map((m) => [m.dataset.metric, m.dataset.metricState])),
    reasons: [...c.querySelectorAll('[data-metric-reason]')].map((r) => r.textContent),
    cpu: c.querySelector('[data-monitor-value=cpu]')?.textContent ?? '',
    chart: !!c.querySelector('[data-monitor-chart] polyline, [data-monitor-chart] circle'),
  }));`);

async function connectFromMonitor(name) {
  await until(() => s.exec("return !document.querySelector('[data-monitor-connect]').disabled"), 30_000);
  const picked = await s.exec(
    `const sel = document.querySelector('[data-monitor-connect]');
     const opt = [...sel.options].find((o) => o.textContent.startsWith(arguments[0] + ' ('));
     if (!opt) return false;
     Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(sel, opt.value);
     sel.dispatchEvent(new Event('change', { bubbles: true }));
     return true;`,
    [name],
  );
  if (!picked) console.log(`    (no option for ${name})`);
  for (let i = 0; i < 40; i++) {
    if (await s.hasText("Accept and remember", 200)) {
      await s.click(await s.button("Accept and remember"));
      break;
    }
    if ((await cards()).some((c) => c.name === name)) break;
    await sleep(250);
  }
}

const rows = () =>
  s.exec(`return [...document.querySelectorAll('[data-history-row]')].map((r) => ({
    id: r.dataset.historyRow, action: r.dataset.action, cells: [...r.cells].map((c) => c.textContent),
  }));`);
const total = () => s.exec("const t = document.querySelector('[data-history-total]'); return t && t.dataset.historyTotal !== '' ? Number(t.dataset.historyTotal) : null;");
async function settled() {
  await sleep(400);
  await until(async () => (await total()) !== null, 10_000, 100);
  return total();
}

async function typeInTerminal(id, text) {
  for (let i = 0; i < text.length; i += 3) {
    await s.invoke("terminal_input", { id, data: text.slice(i, i + 3), binary: false });
    await sleep(30);
  }
}

async function main() {
  console.log(`App: ${APP}\nData: ${root}`);
  await waitDriver();
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1500, height: 1000 });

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
  for (const [n, p] of [["ubuntu", 2202], ["busybox", 2206], ["lab", 2207]]) await s.invoke("connection_save", conn(n, p));
  const st = await s.invoke("settings_get");
  await s.invoke("settings_update", { settings: { ...st, monitorIntervalSeconds: 2 } });
  await s.exec("location.reload()");
  await s.css("a[href='#/monitor']", 20_000);

  console.log("1. Remote Monitor: one card per connected server");
  await s.click(await s.css("a[href='#/monitor']"));
  check(await s.hasText("Connect to a server to see its CPU", 10_000), "empty state explains what the monitor does");
  await connectFromMonitor("ubuntu");
  const ready = await until(async () => {
    const c = (await cards()).find((x) => x.name === "ubuntu");
    return c && c.metrics.cpu === "available" && c.metrics.memory === "available" && c.metrics.disks === "available" ? c : null;
  }, 30_000);
  check(!!ready, "ubuntu: CPU (second reading), memory and disks available");
  check(/ubuntu2404/.test(ready?.system ?? "") && /Linux/.test(ready?.system ?? ""), `system line (${ready?.system})`);
  check(ready?.metrics.uptime === "available" && ready?.metrics.load === "available", "uptime and load available");
  check(/%/.test(ready?.cpu ?? ""), `CPU shows a percentage (${ready?.cpu})`);
  await connectFromMonitor("busybox");
  const bb = await until(async () => {
    const c = (await cards()).find((x) => x.name === "busybox");
    return c && c.metrics.cpu === "available" && c.metrics.disks === "available" ? c : null;
  }, 30_000);
  check(!!bb, "BusyBox server: metrics available through BusyBox tools");
  await connectFromMonitor("lab");
  const lab = await until(async () => {
    const c = (await cards()).find((x) => x.name === "lab");
    return c && c.metrics.disks === "unavailable" && c.metrics.memory === "available" ? c : null;
  }, 30_000);
  check(!!lab, "lab without df: storage «Not available», the rest available");
  check(
    (lab?.reasons ?? []).some((r) => /df -P -k: command not installed/.test(r)) && (lab?.reasons ?? []).some((r) => /df -k: command not installed/.test(r)),
    `reason lists every source tried (${JSON.stringify(lab?.reasons)})`,
  );
  await until(async () => (await cards()).filter((c) => c.chart).length >= 2, 10_000);
  check((await cards()).every((c) => c.stale === "false"), "fresh samples are not marked as old");
  await s.shot("p6-01-monitor");
  await s.exec("document.querySelector('[data-monitor-card] [data-metric=disks]')?.scrollIntoView()");

  console.log("2. Sampling pauses when the view is left and while locked");
  const windows = [];
  await s.click(await s.css("a[href='#/']"));
  await sleep(1500); // the stop request reaches the backend
  let t0 = Date.now();
  await sleep(10_000);
  windows.push({ what: "view left", from: t0, to: Date.now() });
  await s.click(await s.css("a[href='#/monitor']"));
  const t1 = Date.now();
  const resumed = await until(async () => {
    const c = (await cards()).find((x) => x.name === "ubuntu");
    return c && c.stale === "false" ? c : null;
  }, 15_000);
  check(!!resumed && Date.now() - t1 < 15_000, "sampling resumes on return");
  await s.click(await s.button("Lock"));
  await s.css("input[type=password]", 10_000);
  await sleep(1500);
  t0 = Date.now();
  await sleep(10_000);
  windows.push({ what: "locked", from: t0, to: Date.now() });
  writeFileSync(join(SHOTS, "p6-pause-windows.json"), JSON.stringify(windows, null, 1));
  await s.type(await s.css("input[type=password]"), PASSWORD);
  await s.click(await s.button("Unlock"));
  await s.css("a[href='#/monitor']", 20_000);
  await s.click(await s.css("a[href='#/monitor']"));
  check(!!(await until(async () => (await cards()).length >= 3 && (await cards()).every((c) => c.metrics.memory)), 20_000), "after unlocking the cards come back (sessions kept)");

  console.log("3. History: search, filters, sorting and detail");
  await s.click(await s.css("a[href='#/history']"));
  const n0 = await settled();
  check(n0 > 5, `events recorded (${n0})`);
  await s.type(await s.css("[data-history-search]"), "busybox");
  await settled();
  const found = await rows();
  check(found.length > 0 && found.every((r) => r.cells[3].includes("busybox")), `search finds busybox events only (${found.length})`);
  await s.exec("const i = document.querySelector('[data-history-search]'); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(i, ''); i.dispatchEvent(new Event('input', { bubbles: true }));");
  await settled();
  await s.click(await s.css("[data-history-category=host_key]"));
  await settled();
  const hk = await rows();
  check(hk.length === 3 && hk.every((r) => r.action === "host_key_accepted"), `category filter: 3 accepted host keys (${hk.length})`);
  await s.click(await s.css("[data-history-category=host_key]"));
  await s.click(await s.css("[data-history-category=security]"));
  await settled();
  check((await rows()).some((r) => r.action === "vault_locked_manual"), "the lock appears under Security");
  await s.click(await s.css("[data-history-category=security]"));
  await settled();
  await s.click(await s.css("[data-history-sort=server]"));
  await settled();
  const servers = (await rows()).map((r) => r.cells[3]);
  const sorted = [...servers].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  check(JSON.stringify(servers) === JSON.stringify(sorted), "sorting by server");
  await s.click(await s.css("[data-history-sort=occurred_at]"));
  await settled();
  await s.click(await s.css("[data-history-server]"));
  await s.click(await s.xpath("//select[@data-history-server]/option[starts-with(normalize-space(), 'lab')]"));
  await settled();
  check((await rows()).every((r) => r.cells[3].startsWith("lab")), "server filter");
  await s.shot("p6-02-history");
  const first = (await rows())[0];
  await s.exec(`document.querySelector('[data-history-row="${first.id}"]').click()`);
  check(await s.hasText("Event details", 5000), "detail dialog opens");
  check(!!(await s.css("[data-history-detail]")), "detail lists every field");
  await s.shot("p6-03-detail");
  await s.chord([""], "").catch(() => undefined);
  await s.exec("document.querySelector('[role=dialog] button[aria-label=Close]')?.click()");
  await sleep(300);

  console.log("4. Command history: off by default, encrypted, no passwords");
  const sessions = await s.invoke("sessions_list");
  const ubuConn = (await s.invoke("connections_list")).find((c) => c.name === "ubuntu");
  const ubuSession = sessions.find((x) => x.connectionId === ubuConn.id && x.state === "connected");
  const term = await s.invoke("terminal_open", { sessionId: ubuSession.id, cols: 100, rows: 30, adoptSession: false });
  await sleep(1500);
  await typeInTerminal(term.id, `echo off-by-default-${TAG}\r`);
  await sleep(800);
  await s.click(await s.css("a[href='#/settings']"));
  await s.click(await s.css("[data-setting=commandHistoryEnabled]"));
  await until(async () => (await s.invoke("settings_get")).commandHistoryEnabled, 5000);
  await typeInTerminal(term.id, `echo e2e-cmd-${TAG}\r`);
  await sleep(800);
  await typeInTerminal(term.id, "read -s -p 'Password: ' X\r");
  await sleep(800);
  await typeInTerminal(term.id, `e2e-secret-${TAG}\r`);
  await sleep(800);
  await s.click(await s.css("a[href='#/history']"));
  await s.click(await s.css("[data-history-tab=commands]"));
  await s.css("[data-commands-view]", 10_000);
  const cmds = () => s.exec("return [...document.querySelectorAll('[data-command-entry] code')].map((c) => c.textContent)");
  const list = await until(async () => {
    const l = await cmds();
    return l.length ? l : null;
  }, 10_000);
  check((list ?? []).includes(`echo e2e-cmd-${TAG}`), "typed command recorded");
  check((list ?? []).includes("read -s -p 'Password: ' X"), "the read command itself is recorded");
  check(!(list ?? []).some((c) => c.includes("e2e-secret") || c.includes("off-by-default")), "neither the hidden password nor lines typed while off");
  await s.shot("p6-04-commands");

  console.log("5. Export: CSV without commands, JSON with them only on request");
  await s.click(await s.css("[data-history-tab=activity]"));
  await settled();
  await s.click(await s.css("[data-history-export]"));
  await s.click(await s.css("[data-export-format=csv]"));
  await s.click(await s.css("[data-export-run]"));
  check(await s.hasText("events exported", 10_000), "export confirmed");
  await s.click(await s.css("[data-history-export]"));
  await s.click(await s.css("[data-export-format=json]"));
  await s.click(await s.css("[data-export-commands]"));
  await s.shot("p6-05-export");
  await s.click(await s.css("[data-export-run]"));
  await sleep(1500);
  const files = readdirSync(EXPORTS).sort();
  const csv = files.find((f) => f.endsWith(".csv"));
  const json = files.find((f) => f.endsWith(".json"));
  check(!!csv && !!json, `two files written (${files.join(", ")})`);
  const csvText = csv ? readFileSync(join(EXPORTS, csv), "utf8") : "";
  const jsonText = json ? readFileSync(join(EXPORTS, json), "utf8") : "";
  check(csvText.startsWith("occurred_at,category,action") && csvText.includes("lab"), "CSV has a header and the filtered server's events");
  check(!csvText.includes(`e2e-cmd-${TAG}`), "CSV without the command history");
  check(JSON.parse(jsonText).commands?.some((c) => c.command === `echo e2e-cmd-${TAG}`), "JSON includes commands when asked");
  check(![csvText, jsonText].some((t) => t.includes("alice-test-password") || t.includes(PASSWORD) || t.includes(`e2e-secret-${TAG}`)), "no password in any export");

  console.log("6. Turning it off stops recording; clearing removes everything");
  await s.click(await s.css("a[href='#/settings']"));
  await s.click(await s.css("[data-setting=commandHistoryEnabled]"));
  await until(async () => !(await s.invoke("settings_get")).commandHistoryEnabled, 5000);
  await typeInTerminal(term.id, `echo after-off-${TAG}\r`);
  await sleep(800);
  const h = await s.invoke("command_history", { server: null, text: "" });
  check(!h.entries.some((e) => e.command.includes("after-off")), "nothing recorded after turning it off");
  await s.click(await s.css("a[href='#/history']"));
  await s.click(await s.css("[data-history-tab=commands]"));
  await s.click(await s.css("[data-commands-clear]"));
  await s.click(await s.css("[data-commands-clear-run]"));
  check(await s.hasText("No commands recorded", 10_000), "command history cleared");
  check((await s.invoke("command_history", { server: null, text: "" })).stored === 0, "no rows left");
  await s.invoke("terminal_close", { id: term.id });

  await s.click(await s.css("[data-history-tab=activity]"));
  await settled();
  await s.click(await s.css("[data-history-clear]"));
  await s.click(await s.css("[data-clear-mode=all]"));
  await s.shot("p6-06-clear");
  await s.click(await s.css("[data-clear-run]"));
  await sleep(800);
  const left = await s.invoke("activity_query", { query: {} });
  check(left.total >= 1 && left.events[0].action === "history_cleared", `only the «history cleared» record remains (${left.total})`);

  await s.end();
}

main()
  .catch(async (e) => {
    console.error(e);
    await s?.shot("p6-error").catch(() => undefined);
    process.exitCode = 1;
  })
  .finally(() => {
    const f = failures();
    console.log(f ? `\n${f} check(s) failed` : "\nAll checks passed");
    if (f) process.exitCode = 1;
    process.exit();
  });
