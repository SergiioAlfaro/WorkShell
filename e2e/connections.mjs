#!/usr/bin/env node
// End-to-end test of Phase 3 (connections) through the real window, against
// the OpenSSH test servers (`scripts/test-servers.sh up`).
// Usage: xvfb-run -a node e2e/connections.mjs [path-to-binary]

import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const root = mkdtempSync(join(tmpdir(), "sshm-e2e-conn-"));
const env = {
  ...process.env,
  SSHM_DATA_DIR: join(root, "data"),
  SSHM_STATE_DIR: join(root, "state"),
  SSHM_CACHE_DIR: join(root, "cache"),
  LANGUAGE: "en",
  LANG: "en_US.UTF-8",
  SSH_AUTH_SOCK: "",
};
const { driver, check, failures } = setup({ app: APP, shots: SHOTS, env });

const field = (s, label) => s.xpath(`//label[normalize-space()="${label}"]/following::input[1]`);
const clearAndType = async (s, el, text) => {
  await s.click(el);
  await s.type(el, "a"); // Ctrl+A
  await s.type(el, "");
  await s.type(el, text);
};

async function main() {
  console.log(`App: ${APP}\nData: ${root}`);
  await waitDriver();
  const s = await Session.start(APP, SHOTS);

  console.log("1. Set up");
  await s.click(await s.button("Continue"));
  await s.click(await s.button("Continue"));
  const [p1, p2] = await s.all("input[type=password]");
  await s.type(p1, PASSWORD);
  await s.type(p2, PASSWORD);
  await s.click(await s.css("input[type=checkbox]"));
  await s.click(await s.button("Create and continue"));
  check(await s.hasText("Create your first connection", 20_000), "vault created");

  console.log("2. Sensitive group and connection");
  await s.click(await s.css("a[href='#/connections']"));
  await s.click(await s.button("New group"));
  await s.type(await field(s, "Name"), "Production");
  await s.click(await s.css("button[aria-label='Red']"));
  await s.click(await s.xpath("//span[normalize-space()='Sensitive group']/preceding::input[@type='checkbox'][1]"));
  await s.click(await s.button("Save"));
  check(await s.hasText("Production"), "group created");

  await s.click(await s.button("New connection"));
  await s.type(await field(s, "Name"), "alice-2201");
  await s.type(await field(s, "Server (IP or domain)"), "127.0.0.1");
  await clearAndType(s, await field(s, "Port"), "2201");
  await s.type(await field(s, "User"), "alice");
  await s.click(await s.xpath("//select[option[normalize-space()='No group']]/option[normalize-space()='Production']"));
  await s.click(await s.xpath("//button[@role='tab' and normalize-space()='Authentication']"));
  await s.click(await s.css("input[aria-label='Private key']")); // disable public key
  await s.click(await s.xpath("//label[contains(normalize-space(), 'Save the password')]/input"));
  await s.type(await field(s, "Password"), "alice-test-password");
  await s.shot("p3-01-form-auth");
  await s.click(await s.button("Create"));
  check(await s.hasText("alice@127.0.0.1:2201"), "connection created and selected");

  console.log("3. Test connection (unknown host prompt)");
  await s.click(await s.button("Test"));
  check(await s.hasText("Unknown server", 15_000), "unknown host dialog shown");
  const focused = await s.exec("return document.activeElement && document.activeElement.textContent");
  check(focused === "Reject", `Reject has the focus (${focused})`);
  check(await s.hasText("SHA256:"), "fingerprint shown");
  await s.shot("p3-02-unknown-host");
  await s.click(await s.button("Accept and remember"));
  check(await s.hasText("The connection works.", 20_000), "test passed");
  check(await s.hasText("SCP available"), "SFTP and SCP checked");
  await s.shot("p3-03-test-ok");
  await s.click(await s.xpath("//div[contains(@class,'border-t')]/button[normalize-space()='Close']"));

  console.log("4. Connect, lock keeps the session, disconnect");
  await s.click(await s.button("Connect"));
  check(await s.hasText("Connected to alice-2201", 20_000), "connected without asking again (key remembered)");
  check(await s.hasText("1 session"), "status bar counts the session");
  await s.shot("p3-04-connected");
  await s.click(await s.button("Lock"));
  const pw = await s.css("input[type=password]", 10_000);
  await s.type(pw, PASSWORD);
  await s.click(await s.button("Unlock"));
  check(await s.hasText("1 session", 15_000), "session kept while locked (Q-03)");
  await s.click(await s.css("a[href='#/connections']"));
  await s.click(await s.xpath("//button[@data-connection-row]//span[normalize-space()='alice-2201']"));
  await s.click(await s.button("Disconnect"));
  check(await s.hasText("0 sessions", 10_000), "disconnected");
  check(await s.hasText("Closed", 10_000), "history shows the closed session");

  console.log("5. Changed host key is blocked");
  const kh = join(root, "data", "known_hosts");
  const text = readFileSync(kh, "utf8");
  writeFileSync(kh, text.replace(/ssh-ed25519 \S+/, "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIL7Zf3m5HkY9Qm3k7t8bVxq2l0W1n5h3b2c9v8x7y6z5"));
  await s.click(await s.button("Connect"));
  check(await s.hasText("The server's identity has CHANGED", 15_000), "changed-key warning");
  check(!(await s.hasText("Accept", 1000)), "no way to accept the changed key");
  await s.shot("p3-05-host-key-changed");
  await s.click(await s.button("Open known hosts"));
  check(await s.hasText("Known hosts", 10_000), "known hosts page opened");
  await s.shot("p3-06-known-hosts");

  console.log("6. Sensitive delete needs the name");
  await s.click(await s.css("a[href='#/connections']"));
  await s.click(await s.xpath("//button[@data-connection-row]//span[normalize-space()='alice-2201']"));
  await s.click(await s.xpath("//aside//button[normalize-space()='Delete']"));
  const del = await s.xpath("//div[@role='dialog']//button[normalize-space()='Delete']");
  check(!(await s.enabled(del)), "delete disabled before typing the name");
  await s.type(await field(s, "alice-2201"), "alice-2201");
  await s.shot("p3-07-delete-sensitive");
  await s.click(del);
  check(await s.hasText("No connections yet.", 10_000), "deleted");

  await s.end();
  console.log(failures() ? `\n${failures()} check(s) failed` : "\nAll checks passed");
  driver.kill();
  process.exit(failures() ? 1 : 0);
}

main().catch(async (e) => {
  console.error(e);
  await sleep(10);
  driver.kill();
  process.exit(2);
});
