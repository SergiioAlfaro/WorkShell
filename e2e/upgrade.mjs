#!/usr/bin/env node
// Data survives package upgrades (Phase 8), including the rename from SSH
// Manager to WorkShell (0.11.0). Uses the default data folders of the user
// running it, so run it as a throw-away user (scripts/upgrade-test.sh).
//   node e2e/upgrade.mjs seed   <binary>   first run: vault, group, connection with saved password
//   node e2e/upgrade.mjs verify <binary>   unlock, find them, open a terminal with the saved password
// Needs the test SSH server on 127.0.0.1:2201.

import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const [mode, bin] = process.argv.slice(2);
const APP = resolve(bin ?? "/usr/bin/workshell");
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const env = { ...process.env, LANGUAGE: "en", LANG: "en_US.UTF-8" };
for (const k of ["SSHM_DATA_DIR", "SSHM_STATE_DIR", "SSHM_CACHE_DIR"]) delete env[k];
const { check, failures } = setup({ app: APP, shots: SHOTS, env });

async function main() {
  if (mode !== "seed" && mode !== "verify") throw new Error("usage: upgrade.mjs seed|verify [binary]");
  await waitDriver();
  const s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1280, height: 820 });
  const version = (await s.invoke("app_info").catch(() => ({}))).version ?? "?";
  console.log(`${mode} with ${APP} (${version})`);
  if (mode === "seed") {
    check(await s.hasText("Welcome to", 20_000), "first run (no data yet: SSH Manager or WorkShell welcome)");
    await s.click(await s.button("Continue"));
    await s.click(await s.button("Continue"));
    const [p1, p2] = await s.all("input[type=password]");
    await s.type(p1, PASSWORD);
    await s.type(p2, PASSWORD);
    await s.click(await s.css("input[type=checkbox]"));
    await s.click(await s.button("Create and continue"));
    check(await s.hasText("Create your first connection", 20_000), "vault created");
    const group = await s.invoke("group_save", { id: null, input: { name: "Upgrade", description: "", color: "violet", isSensitive: false } });
    await s.invoke("connection_save", {
      id: null,
      input: {
        name: "survivor", host: "127.0.0.1", port: 2201, username: "alice", description: "created before the upgrade", groupId: group.id,
        authMethods: ["password"], keyPath: null, password: { action: "set", value: "alice-test-password" },
        passphrase: { action: "keep" }, jumpConnectionId: null, transferProtocol: "sftp",
        options: { connectTimeoutSecs: 15, keepaliveSecs: 30, compression: false, legacyAlgorithms: false }, isFavorite: true,
      },
    });
    check(true, "group and connection with a saved password created");
    // Preferences (plain file) and settings (encrypted database).
    const prefs = await s.invoke("prefs_get");
    await s.invoke("prefs_set", { prefs: { ...prefs, theme: "dark" } });
    const settings = await s.invoke("settings_get");
    await s.invoke("settings_update", { settings: { ...settings, autoLockMinutes: 30 } });
    // Port knocking exists from 0.10.0 on.
    if (newer(version, "0.10.0")) {
      await s.invoke("connection_save", {
        id: null,
        input: {
          name: "knocked", host: "127.0.0.1", port: 2201, username: "alice", description: "", groupId: null,
          authMethods: ["password"], keyPath: null, password: { action: "keep" }, passphrase: { action: "keep" },
          jumpConnectionId: null, transferProtocol: "sftp",
          options: { connectTimeoutSecs: 15, keepaliveSecs: 30, compression: false, legacyAlgorithms: false },
          portKnocking: { enabled: false, steps: [{ port: 7000, protocol: "tcp" }, { port: 8000, protocol: "udp" }], delayMs: 150, timeoutMs: 3000, retries: 1, retryIntervalMs: 500 },
          isFavorite: false,
        },
      });
      check(true, "connection with a port-knocking configuration created");
    }
  } else {
    check((await s.hasText("is locked", 20_000)) && !(await s.hasText("Welcome to", 500)), "existing vault found (unlock screen, not first run)");
    check(!(await s.hasText("SSH Manager", 500)), "no visible SSH Manager name on the unlock screen");
    await s.type(await s.css("input[type=password]"), PASSWORD);
    await s.click(await s.button("Unlock"));
    await s.css("a[href='#/connections']", 20_000);
    const list = await s.invoke("connections_list");
    const conns = (Array.isArray(list) ? list : (list.connections ?? [])).map((c) => c.connection ?? c);
    const c = conns.find((x) => x.name === "survivor");
    check(!!c && c.description === "created before the upgrade", "connection kept");
    const groups = await s.invoke("groups_list");
    check((Array.isArray(groups) ? groups : []).some((g) => g.name === "Upgrade"), "group kept");
    const settings = await s.invoke("settings_get");
    check(Array.isArray(settings.dashboardLayout) && settings.dashboardLayout.length === 9, "settings readable, new fields with defaults");
    check(settings.autoLockMinutes === 30, `settings kept (auto-lock ${settings.autoLockMinutes} min)`);
    check((await s.invoke("prefs_get")).theme === "dark", "preferences kept (dark theme)");
    const events = (await s.invoke("activity_query", { query: { limit: 200 } })).events ?? [];
    check(events.some((e) => e.action === "vault_created"), `activity history kept (${events.length} events)`);
    const knocked = conns.find((x) => x.name === "knocked");
    if (knocked) {
      const k = knocked.portKnocking;
      check(!!k && !k.enabled && k.steps.length === 2 && k.steps[1].protocol === "udp" && k.delayMs === 150, "port-knocking configuration kept");
    }
    if (c) {
      await s.exec("location.hash = arguments[0]", [`#/connections?id=${c.id}`]);
      await sleep(800);
      await s.click(await s.button("Open terminal"));
      let ok = false;
      const end = Date.now() + 25_000;
      while (Date.now() < end && !ok) {
        for (const b of await s.all("[role=dialog] button")) if ((await s.text(b)) === "Accept and remember") await s.click(b);
        ok = (await s.exec("const v = document.querySelector('[data-terminal-key]:not(.invisible)'); return v && v.dataset.terminalStatus")) === "running";
        await sleep(250);
      }
      check(ok, "saved password still decrypts: terminal opened without asking");
    }
  }
  await s.end();
  process.exit(failures() ? 1 : 0);
}

/** a >= b for dotted versions. */
function newer(a, b) {
  const x = String(a).split(".").map(Number);
  const y = b.split(".").map(Number);
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return true;
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
