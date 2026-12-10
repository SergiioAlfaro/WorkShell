#!/usr/bin/env node
// Security probes from inside the real WebView (Phase 8 review), as an
// attacker who managed to run script in the interface would try:
//   - plugins and commands the capability does not grant are refused;
//   - the CSP blocks network access and inline script;
//   - with the application locked, data commands answer VAULT_LOCKED;
//   - no command hands a stored secret to the interface.
// Usage: xvfb-run -a node e2e/security.mjs [binary]

import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const SECRET = "MARKER-secret-6f1e9c";
const root = mkdtempSync(join(tmpdir(), "sshm-e2e-sec-"));
const env = { ...process.env, SSHM_DATA_DIR: join(root, "data"), SSHM_STATE_DIR: join(root, "state"), SSHM_CACHE_DIR: join(root, "cache"), LANGUAGE: "en", LANG: "en_US.UTF-8" };
const { check, failures } = setup({ app: APP, shots: SHOTS, env });

async function refused(s, cmd, args = {}) {
  try {
    await s.invoke(cmd, args);
    return false;
  } catch (e) {
    return String(e.message || e);
  }
}

async function main() {
  await waitDriver();
  const s = await Session.start(APP, SHOTS);
  await s.click(await s.button("Continue"));
  await s.click(await s.button("Continue"));
  const [p1, p2] = await s.all("input[type=password]");
  await s.type(p1, PASSWORD);
  await s.type(p2, PASSWORD);
  await s.click(await s.css("input[type=checkbox]"));
  await s.click(await s.button("Create and continue"));
  check(await s.hasText("Create your first connection", 20_000), "vault created");
  const saved = await s.invoke("connection_save", {
    id: null,
    input: {
      name: "probe", host: "127.0.0.1", port: 2201, username: "alice", description: "", groupId: null,
      authMethods: ["password"], keyPath: null, password: { action: "set", value: SECRET }, passphrase: { action: "set", value: SECRET + "-pp" },
      jumpConnectionId: null, transferProtocol: "sftp",
      options: { connectTimeoutSecs: 15, keepaliveSecs: 30, compression: false, legacyAlgorithms: false }, isFavorite: false,
    },
  });

  console.log("1. Capabilities");
  for (const [cmd, args] of [
    ["plugin:fs|read_text_file", { path: "/etc/passwd" }],
    ["plugin:shell|execute", { program: "sh", args: ["-c", "id"] }],
    ["plugin:opener|open_path", { path: "/usr/bin/xterm" }],
    ["plugin:opener|open_url", { url: "file:///etc/passwd" }],
    ["plugin:clipboard-manager|read_text", {}],
    ["plugin:dialog|save", {}],
    ["no_such_command", {}],
  ]) {
    const r = await refused(s, cmd, args);
    check(!!r, `${cmd} refused${r ? ` (${r.slice(0, 70)})` : " — IT RAN"}`);
  }
  const url = await refused(s, "open_external_url", { url: "file:///etc/passwd" });
  check(!!url, `open_external_url only takes http/https (${String(url).slice(0, 60)})`);

  console.log("2. Content Security Policy");
  const net = await s.execAsync(`try { await fetch("https://example.com/"); return "fetched"; } catch (e) { return "blocked"; }`);
  check(net === "blocked", `fetch to the internet is blocked (${net})`);
  const inline = await s.execAsync(`
    window.__inl = 0;
    const sc = document.createElement("script"); sc.textContent = "window.__inl = 1"; document.head.appendChild(sc);
    await new Promise((r) => setTimeout(r, 200)); return window.__inl;`);
  check(inline === 0, "inline <script> does not run");
  const img = await s.execAsync(`
    return await new Promise((r) => { const i = new Image(); i.onload = () => r("loaded"); i.onerror = () => r("blocked"); i.src = "https://example.com/x.png?" + Date.now(); setTimeout(() => r("blocked"), 3000); });`);
  check(img === "blocked", `remote images are blocked (${img})`);

  console.log("3. Secrets never reach the interface");
  const dump = JSON.stringify([await s.invoke("connection_get", { id: saved.id }), await s.invoke("connections_list"), await s.invoke("settings_get"), await s.invoke("dashboard_summary")]);
  check(!dump.includes(SECRET), "no command returns the stored password or passphrase");
  check(/"hasPassword":true/.test(dump) && /"hasPassphrase":true/.test(dump), "only the fact that a secret is stored");

  console.log("4. Locked means locked");
  await s.invoke("vault_lock");
  await sleep(300);
  for (const [cmd, args] of [
    ["connections_list", {}],
    ["connection_get", { id: saved.id }],
    ["activity_query", { query: { text: "", categories: [], outcomes: [], server: null, from: null, to: null, sort: "occurred_at", ascending: false, offset: 0, limit: 10 } }],
    ["clipboard_read_text", {}],
    ["local_list", { path: "/" }],
    ["data_backup", {}],
    ["session_open", { connectionId: saved.id, confirmRetry: false }],
  ]) {
    const r = await refused(s, cmd, args);
    check(!!r && /VAULT_LOCKED/.test(r), `${cmd} → VAULT_LOCKED${r && !/VAULT_LOCKED/.test(r) ? ` (got ${r.slice(0, 60)})` : ""}`);
  }
  await s.end();
  process.exit(failures() ? 1 : 0);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
