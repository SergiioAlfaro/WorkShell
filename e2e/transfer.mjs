#!/usr/bin/env node
// End-to-end test of Phase 5a (file panels and SFTP transfers) through the
// real window, against the OpenSSH test servers (`scripts/test-servers.sh up`).
// Usage: xvfb-run -a node e2e/transfer.mjs [path-to-binary]

import { mkdirSync, mkdtempSync, existsSync, readdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const root = mkdtempSync(join(tmpdir(), "sshm-e2e-xfer-"));
const env = {
  ...process.env,
  SSHM_DATA_DIR: join(root, "data"),
  SSHM_STATE_DIR: join(root, "state"),
  SSHM_CACHE_DIR: join(root, "cache"),
  XDG_DATA_HOME: join(root, "xdg-data"),
  LANGUAGE: "en",
  LANG: "en_US.UTF-8",
  SSH_AUTH_SOCK: "",
};
const { check, failures } = setup({ app: APP, shots: SHOTS, env });
const K = { enter: "\uE007", ctrl: "\uE009", f2: "\uE032", f7: "\uE037", del: "\uE017" };
const REMOTE_DIR = `e2e ñ ${Date.now() % 100000}`;

let s;

// ----- local fixture -------------------------------------------------------
const work = join(root, "work");
const src = join(work, "src ✓");
mkdirSync(join(src, "carpeta con espacios", "sub"), { recursive: true });
writeFileSync(join(src, "café 漢字.txt"), "hola café\n");
writeFileSync(join(src, "it's \"quoted\".txt"), "quotes\n");
writeFileSync(join(src, "empty.bin"), "");
writeFileSync(join(src, "carpeta con espacios", "sub", "deep 🚀.txt"), "deep\n");
symlinkSync("/etc/passwd", join(src, "link-to-passwd"));
mkdirSync(join(work, "dl"));
writeFileSync(join(work, "big.bin"), Buffer.alloc(300 * 1024 * 1024, 7));

/** Names listed in a panel. */
const names = (side) =>
  s.exec(`return [...document.querySelectorAll('[data-file-list="${side}"] [role=option]')].map((e) => e.dataset.name);`);
async function waitNames(side, pred, timeout = 15_000) {
  const end = Date.now() + timeout;
  let last = [];
  while (Date.now() < end) {
    last = await names(side);
    if (pred(last)) return true;
    await sleep(200);
  }
  console.log(`    (${side} panel: ${JSON.stringify(last)})`);
  return false;
}
async function goTo(side, path) {
  await s.click(await s.css(`[data-panel="${side}"] [data-path-bar]`));
  const input = await s.css(`[data-panel="${side}"] input[aria-label="Path"]`);
  await s.exec(`document.querySelector('[data-panel="${side}"] input[aria-label="Path"]').select()`);
  await s.type(input, path + K.enter);
}
const row = (side, name) => s.css(`[data-file-list="${side}"] [data-name="${CSS_escape(name)}"]`);
function CSS_escape(v) {
  return v.replace(/["\\]/g, "\\$&");
}
async function focusList(side) {
  await s.exec(`document.querySelector('[data-file-list="${side}"]').focus()`);
}
async function selectAll(side) {
  await focusList(side);
  await s.chord([K.ctrl], "a");
}
async function lastTransfer() {
  return s.exec(`const r = document.querySelector('[data-transfer-id]'); return r ? r.dataset.transferState : null;`);
}
async function waitTransferState(states, timeout = 60_000) {
  const end = Date.now() + timeout;
  let st = null;
  while (Date.now() < end) {
    st = await lastTransfer();
    if (states.includes(st)) return st;
    await sleep(200);
  }
  return st;
}

async function main() {
  console.log(`App: ${APP}\nData: ${root}`);
  await waitDriver();
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1400, height: 900 });

  console.log("0. Set up vault and servers");
  await s.click(await s.button("Continue"));
  await s.click(await s.button("Continue"));
  const [p1, p2] = await s.all("input[type=password]");
  await s.type(p1, PASSWORD);
  await s.type(p2, PASSWORD);
  await s.click(await s.css("input[type=checkbox]"));
  await s.click(await s.button("Create and continue"));
  check(await s.hasText("Create your first connection", 20_000), "vault created");
  const group = await s.invoke("group_save", { id: null, input: { name: "Production", description: "", color: "red", isSensitive: true } });
  const conn = (name, port, groupId) => ({
    id: null,
    input: {
      name, host: "127.0.0.1", port, username: "alice", description: "", groupId,
      authMethods: ["password"], keyPath: null, password: { action: "set", value: "alice-test-password" },
      passphrase: { action: "keep" }, jumpConnectionId: null, transferProtocol: "sftp",
      options: { connectTimeoutSecs: 15, keepaliveSecs: 30, compression: false, legacyAlgorithms: false }, isFavorite: false,
    },
  });
  const web = await s.invoke("connection_save", conn("web-debian", 2201, group.id));
  await s.invoke("connection_save", conn("no-sftp", 2203, null));
  await s.exec("location.reload()");
  await s.css("a[href='#/transfer']", 20_000);

  console.log("1. Panels");
  await s.click(await s.css("a[href='#/transfer']"));
  check(await s.hasText("Choose a server to browse its files.", 10_000), "remote panel asks for a server");
  await goTo("local", work);
  check(await waitNames("local", (n) => n.includes("src ✓") && n.includes("big.bin")), "local panel navigates via the path bar");
  await s.click(await s.xpath(`//select[@data-server-select]/option[normalize-space()='no-sftp (alice@127.0.0.1)']`));
  for (let i = 0; i < 40 && !(await s.hasText("Accept and remember", 200)); i++) await sleep(250);
  if (await s.hasText("Accept and remember", 200)) await s.click(await s.button("Accept and remember"));
  check(await s.hasText("SCP-only mode", 15_000), "server without SFTP switches to SCP-only mode");
  await s.click(await s.xpath(`//select[@data-server-select]/option[normalize-space()='web-debian (alice@127.0.0.1)']`));
  for (let i = 0; i < 40 && !(await s.hasText("Accept and remember", 200)); i++) await sleep(250);
  await s.click(await s.button("Accept and remember"));
  const bar = await s.css("[data-panel=remote] [data-path-bar]", 20_000).catch(() => null);
  const shown = bar && (await s.exec("return document.querySelector('[data-panel=remote] [data-path-bar]').textContent"));
  check(shown === "/home/alice", `remote panel opens in the login folder (${shown})`);

  console.log("2. Remote folder: create, open");
  await focusList("remote");
  await s.keys(K.f7);
  await s.type(await s.css("[role=dialog] input"), REMOTE_DIR);
  await s.click(await s.button("Create"));
  check(await waitNames("remote", (n) => n.includes(REMOTE_DIR)), "F7 creates a remote folder");
  await s.exec(`document.querySelector('[data-file-list="remote"] [data-name="${REMOTE_DIR}"]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
  check(await waitNames("remote", (n) => n.length === 0), "double click opens it");
  await s.shot("p5-01-panels");

  console.log("3. Upload a selection (symlink reported, not followed)");
  await s.exec(`document.querySelector('[data-file-list="local"] [data-name="src ✓"]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
  check(await waitNames("local", (n) => n.includes("café 漢字.txt")), "local folder opened");
  await selectAll("local");
  await s.click(await s.css("button[aria-label='Upload to web-debian']"));
  check((await waitTransferState(["completed", "partial", "failed"])) === "partial", "upload finishes (partial: the symlink is excluded)");
  check(await waitNames("remote", (n) => ["café 漢字.txt", "it's \"quoted\".txt", "empty.bin", "carpeta con espacios"].every((x) => n.includes(x)) && !n.includes("link-to-passwd")), "remote panel refreshed with the uploaded items");
  await s.click(await s.css("button[aria-label='Details']"));
  check(await s.hasText("Symbolic link (not followed)", 5000), "details explain the excluded symlink");
  await s.shot("p5-02-details");
  await s.click(await s.css("[role=dialog] button[aria-label='Close']"));

  console.log("4. Conflicts: nothing replaced without a decision; apply to all");
  await selectAll("local");
  await s.click(await s.css("button[aria-label='Upload to web-debian']"));
  check(await s.hasText("already exists", 15_000), "conflict dialog appears");
  const conflictText = await s.exec("return document.querySelector('[role=dialog]').textContent");
  check(/web-debian/.test(conflictText) && /Apply to the next \d+ conflicts as well/.test(conflictText), "it names the server and offers «apply to all»");
  await s.shot("p5-03-conflict");
  await s.click(await s.css("[data-apply-all]"));
  await s.click(await s.button("Skip"));
  check((await waitTransferState(["completed", "partial"])) !== null && !(await s.hasText("already exists", 1500)), "one answer resolved every conflict");

  console.log("5. Download with drag and drop");
  await goTo("local", join(work, "dl"));
  await waitNames("local", (n) => n.length === 0);
  await s.exec(`
    const from = document.querySelector('[data-file-list="remote"] [data-name="carpeta con espacios"]');
    const to = document.querySelector('[data-panel="local"]');
    const dt = new DataTransfer();
    from.dispatchEvent(new DragEvent('dragstart', { bubbles: true, dataTransfer: dt }));
    to.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: dt }));
    to.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: dt }));`);
  check((await waitTransferState(["completed"])) === "completed", "dragging a folder to the local panel downloads it");
  check(await waitNames("local", (n) => n.includes("carpeta con espacios")), "local panel refreshed");
  check(existsSync(join(work, "dl", "carpeta con espacios", "sub", "deep 🚀.txt")) && readFileSync(join(work, "dl", "carpeta con espacios", "sub", "deep 🚀.txt"), "utf8") === "deep\n", "downloaded content is identical");

  console.log("6. Rename and delete (sensitive server asks for its name)");
  await s.click(await row("remote", "empty.bin"));
  await focusList("remote");
  await s.keys(K.f2);
  const rn = await s.css("[role=dialog] input");
  await s.exec("document.querySelector('[role=dialog] input').select()");
  await s.type(rn, "renamed ✓.bin");
  await s.click(await s.button("Rename"));
  check(await waitNames("remote", (n) => n.includes("renamed ✓.bin") && !n.includes("empty.bin")), "F2 renames on the server");
  await s.click(await row("remote", "renamed ✓.bin"));
  await focusList("remote");
  await s.keys(K.del);
  check(await s.hasText("Delete on web-debian?", 5000), "delete dialog names the server");
  const delBtn = await s.button("Delete");
  check((await s.enabled(delBtn)) === false, "Delete disabled until the server name is typed");
  await s.type(await s.css("[data-confirm-name]"), "web-debian");
  await s.shot("p5-04-delete-sensitive");
  await s.click(delBtn);
  check(await waitNames("remote", (n) => !n.includes("renamed ✓.bin")), "deleted on the server");

  console.log("7. Local delete goes to the trash");
  await s.click(await row("local", "carpeta con espacios"));
  await focusList("local");
  await s.keys(K.del);
  check(await s.hasText("Move to the trash?", 5000), "local delete asks to move to the trash");
  await s.click(await s.button("Move to trash"));
  if (await s.hasText("The trash is not available", 3000)) await s.click(await s.button("Delete permanently"));
  check(await waitNames("local", (n) => !n.includes("carpeta con espacios")), "deleted locally");
  const trashed = existsSync(join(root, "xdg-data", "Trash", "files")) && readdirSync(join(root, "xdg-data", "Trash", "files")).some((n) => n.startsWith("carpeta con espacios"));
  check(trashed, "it is in the freedesktop trash");

  console.log("8. Cancel leaves nothing under the final name");
  await goTo("local", work);
  await waitNames("local", (n) => n.includes("big.bin"));
  await s.click(await row("local", "big.bin"));
  await s.click(await s.css("button[aria-label='Upload to web-debian']"));
  await waitTransferState(["running"], 10_000);
  await sleep(300);
  await s.shot("p5-05-progress");
  await s.click(await s.css("[data-transfer-id] button[aria-label='Cancel']"));
  check((await waitTransferState(["cancelled"], 20_000)) === "cancelled", "transfer cancelled");
  await sleep(500);
  const remoteNow = await names("remote");
  check(!remoteNow.includes("big.bin") && !remoteNow.some((n) => n.includes(".sshm-")), "no partial file on the server");

  console.log("9. Lock: the queue stays, the remote panel closes");
  await s.chord([K.ctrl, "\uE008"], "L");
  check(await s.hasText("Unlock", 10_000), "locked");
  await s.type(await s.css("input[type=password]"), PASSWORD);
  await s.click(await s.button("Unlock"));
  await s.css("a[href='#/transfer']", 20_000);
  await s.click(await s.css("a[href='#/transfer']"));
  const rows = await s.all("[data-transfer-id]");
  check(rows.length >= 4, `queue restored after unlocking (${rows.length})`);
  check(await s.hasText("Choose a server to browse its files.", 5000), "remote panel closed while locked");
  await s.shot("p5-06-after-unlock");
  // Clean up the remote folder.
  const sessions = await s.invoke("sessions_list");
  const sid = sessions.find((x) => x.connectionId === web.id)?.id;
  if (sid) {
    await s.invoke("remote_open", { sessionId: sid, adoptSession: false });
    await s.invoke("remote_delete", { sessionId: sid, paths: [`/home/alice/${REMOTE_DIR}`], confirmName: "web-debian" });
  }
  await s.end();
}

main()
  .catch(async (e) => {
    console.error(e);
    await s?.shot("p5-error").catch(() => undefined);
    process.exitCode = 1;
  })
  .finally(() => {
    const f = failures();
    console.log(f ? `\n${f} check(s) failed` : "\nAll checks passed");
    if (f) process.exitCode = 1;
    process.exit();
  });
