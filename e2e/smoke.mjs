#!/usr/bin/env node
// End-to-end smoke test of Phase 2 through the real application window,
// using tauri-driver + WebKitWebDriver and the plain W3C WebDriver protocol
// (no extra npm dependencies).
//
// Usage: node e2e/smoke.mjs [path-to-binary]   (needs a display: run under xvfb-run)
// Screenshots are written to e2e/screenshots/.

import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";

const root = mkdtempSync(join(tmpdir(), "sshm-e2e-"));
const env = {
  ...process.env,
  SSHM_DATA_DIR: join(root, "data"),
  SSHM_STATE_DIR: join(root, "state"),
  SSHM_CACHE_DIR: join(root, "cache"),
  LANGUAGE: "en",
  LANG: "en_US.UTF-8",
};

const { driver, ok, fail, failures } = setup({ app: APP, shots: SHOTS, env });

async function main() {
  console.log(`App: ${APP}\nData: ${root}`);
  await waitDriver();
  let s = await Session.start(APP, SHOTS);
  await s.exec("window.resizeTo && window.resizeTo(1280, 800)");

  console.log("1. First run");
  (await s.hasText("Welcome to WorkShell")) ? ok("welcome screen") : fail("welcome screen missing");
  await s.shot("01-welcome");
  await s.click(await s.button("Continue"));
  (await s.hasText("How your data is protected")) ? ok("encryption explained") : fail("explanation missing");
  (await s.hasText("There is no recovery")) ? ok("no-recovery warning shown") : fail("warning missing");
  await s.shot("02-explain");
  await s.click(await s.button("Continue"));

  const [pw1, pw2] = await s.all("input[type=password]");
  await s.type(pw1, PASSWORD);
  await s.type(pw2, "something else entirely");
  (await s.hasText("The passwords do not match.")) ? ok("mismatch detected") : fail("mismatch not detected");
  await s.type(pw2, "".repeat(40));
  await s.type(pw2, PASSWORD);
  const submit = await s.button("Create and continue");
  (await s.enabled(submit)) ? fail("submit enabled before acknowledging") : ok("submit needs acknowledgement");
  await s.click(await s.css("input[type=checkbox]"));
  await s.shot("03-create-password");
  await s.click(submit);

  console.log("2. Dashboard");
  (await s.hasText("Create your first connection", 20_000)) ? ok("dashboard after creation") : fail("dashboard not shown");
  (await s.hasText("Master password created")) ? ok("activity recorded") : fail("activity missing");
  await s.shot("04-dashboard-light");

  console.log("3. Settings, language and theme");
  await s.click(await s.css("a[href='#/settings']"));
  (await s.hasText("Lock automatically after inactivity")) ? ok("settings page") : fail("settings missing");
  await s.click(await s.css("option[value='es']"));
  (await s.hasText("Bloquear automáticamente tras inactividad")) ? ok("language switched live to Spanish") : fail("language switch failed");
  await s.click(await s.button("Oscuro"));
  const theme = await s.exec("return document.documentElement.dataset.theme");
  theme === "dark" ? ok("dark theme applied") : fail(`theme is ${theme}`);
  await s.shot("05-settings-es-dark");

  console.log("4. Lock and unlock");
  await s.click(await s.button("Bloquear"));
  (await s.hasText("WorkShell está bloqueado")) ? ok("locked") : fail("lock screen missing");
  let pw = await s.css("input[type=password]");
  await s.type(pw, "wrong password here");
  await s.click(await s.button("Desbloquear"));
  (await s.hasText("Contraseña maestra incorrecta.")) ? ok("wrong password rejected") : fail("no error for wrong password");
  (await s.attr(pw, "value")) === "" ? ok("field cleared") : fail("field not cleared");
  await s.shot("06-unlock-error");
  await s.type(pw, PASSWORD);
  await s.click(await s.button("Desbloquear"));
  await s.click(await s.css("a[href='#/']", 15_000));
  (await s.hasText("Intento de desbloqueo fallido", 15_000)) ? ok("failed attempt in history") : fail("failed attempt not recorded");
  await s.shot("07-dashboard-es-dark");

  console.log("5. Restart keeps the vault and preferences");
  await s.end();
  await sleep(1000);
  s = await Session.start(APP, SHOTS);
  (await s.hasText("WorkShell está bloqueado", 15_000)) ? ok("asks for master password after restart, in Spanish") : fail("restart state wrong");
  const t = await s.exec("return document.documentElement.dataset.theme");
  t === "dark" ? ok("theme persisted") : fail("theme not persisted");
  await s.shot("08-restart-locked");
  pw = await s.css("input[type=password]");
  await s.type(pw, PASSWORD);
  await s.click(await s.button("Desbloquear"));
  (await s.hasText("Crea tu primera conexión", 15_000)) ? ok("unlocked after restart") : fail("unlock after restart failed");
  await s.end();

  console.log(failures() ? `\n${failures()} check(s) failed` : "\nAll checks passed");
  driver.kill();
  process.exit(failures() ? 1 : 0);
}

main().catch((e) => {
  console.error(e);
  driver.kill();
  process.exit(2);
});
