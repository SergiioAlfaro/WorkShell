#!/usr/bin/env node
// Phase 9 end-to-end checks through the real window, in Spanish (the
// screenshots illustrate the Spanish documentation):
//   1. Port knocking tab: sequence editor, manual test against the knockd
//      test container, saved configuration, connection test with the step;
//   2. Bulk operations: selection (group + server), command with the typed
//      confirmation, per-server results, cancel, destructive warning;
//   3. Bulk upload and download (checked by downloading back);
//   4. axe (WCAG A/AA) on the new screens; no command text or secret in the
//      plain-text logs.
//
// Usage (as an unprivileged user):
//   SSHM_TEST_KNOCK_HOST=<bridge IP of sshm-test-knock-1> \
//   xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/phase9.mjs [binary]
// Needs the test servers on 127.0.0.1:2201, 2202, 2206 and the knock server.

import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const KNOCK = process.env.SSHM_TEST_KNOCK_HOST ?? "";
const PASSWORD = "correct horse battery staple";
const ALICE = "alice-test-password";
const AXE = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
const TAG = `sshm-p9-e2e-${process.pid}`;

const root = mkdtempSync(join(tmpdir(), "sshm-e2e-p9-"));
const env = {
  ...process.env,
  SSHM_DATA_DIR: join(root, "data"),
  SSHM_STATE_DIR: join(root, "state"),
  SSHM_CACHE_DIR: join(root, "cache"),
  LANGUAGE: "es",
  LANG: "es_ES.UTF-8",
  SSH_AUTH_SOCK: "",
};
const { check, failures } = setup({ app: APP, shots: SHOTS, env });
let s;

const go = async (hash) => {
  await s.exec("location.hash = arguments[0]", [hash]);
  await sleep(900);
};
const field = (label) => s.xpath(`//label[normalize-space()="${label}"]/following::input[1]`);
const setValue = (el, value) =>
  s.exec(
    `const el = arguments[0]; const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : el.tagName === 'SELECT' ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
     Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, arguments[1]);
     el.dispatchEvent(new Event(el.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));`,
    [{ "element-6066-11e4-a52e-4f735466cecf": el }, value],
  );

async function axe(name) {
  if (!(await s.exec("return typeof window.axe === 'object'"))) await s.exec(`${AXE}\nreturn true;`);
  const v = await s.execAsync(`
    const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"] }, resultTypes: ["violations"] });
    return r.violations.map((x) => ({ id: x.id, help: x.help, nodes: x.nodes.slice(0, 3).map((n) => n.target.join(" ")) }));`);
  for (const x of v) console.log(`    · ${x.id}: ${x.help} — ${x.nodes.join(", ")}`);
  check(v.length === 0, `axe: ${name} has no WCAG A/AA violations${v.length ? ` (${v.map((x) => x.id).join(", ")})` : ""}`);
}

/** Accepts and remembers any host key question shown (test servers only). */
async function acceptHostKeys(ms = 4000) {
  const end = Date.now() + ms;
  let n = 0;
  while (Date.now() < end) {
    const btn = await s.all("[role=dialog] button, [role=alertdialog] button");
    let clicked = false;
    for (const b of btn) {
      if ((await s.text(b)) === "Aceptar y recordar") {
        await s.click(b);
        clicked = true;
        n++;
        await sleep(300);
      }
    }
    if (!clicked) await sleep(250);
  }
  return n;
}

/** Waits until the newest bulk run is finished; returns it. */
async function waitRun(timeout = 90_000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    const runs = await s.invoke("bulk_runs_list");
    const r = runs[0];
    const transfers = await s.invoke("transfers_list");
    const done = (i) =>
      ["completed", "failed", "cancelled"].includes(i.state) ||
      (i.transferIds.length > 0 && i.transferIds.every((t) => transfers.some((x) => x.id === t && ["completed", "partial", "failed", "cancelled", "interrupted"].includes(x.state))));
    if (r && (r.kind === "command" ? r.finishedAt !== null : r.items.every(done))) return r;
    await sleep(400);
  }
  throw new Error("bulk run did not finish");
}

function filesUnder(dir) {
  const out = [];
  if (!existsSync(dir)) return out;
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) out.push(...filesUnder(p));
    else out.push(p);
  }
  return out;
}

async function main() {
  console.log(`App: ${APP}\nData: ${root}\nKnock server: ${KNOCK || "(not given)"}`);
  await waitDriver();
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1440, height: 920 });

  console.log("1. Set up (Spanish)");
  await setValue(await s.css("select"), "es");
  await sleep(800);
  await s.click(await s.button("Continuar"));
  await s.click(await s.button("Continuar"));
  const [p1, p2] = await s.all("input[type=password]");
  await s.type(p1, PASSWORD);
  await s.type(p2, PASSWORD);
  await s.click(await s.css("input[type=checkbox]"));
  await s.click(await s.button("Crear y continuar"));
  check(await s.hasText("Crea tu primera conexión", 20_000), "vault created");

  const base = (name, host, port, extra = {}) => ({
    name, host, port, username: "alice", description: "", groupId: null, authMethods: ["password"], keyPath: null,
    password: { action: "set", value: ALICE }, passphrase: { action: "keep" }, jumpConnectionId: null,
    transferProtocol: "sftp", options: { connectTimeoutSecs: 5, keepaliveSecs: 10, compression: false, legacyAlgorithms: false },
    portKnocking: null, isFavorite: false, ...extra,
  });
  const prod = await s.invoke("group_save", { id: null, input: { name: "Producción", description: "", color: "red", isSensitive: true } });
  const web = await s.invoke("group_save", { id: null, input: { name: "Web", description: "", color: "violet", isSensitive: false } });
  const deb = await s.invoke("connection_save", { id: null, input: base("debian13", "127.0.0.1", 2201, { groupId: prod.id }) });
  const ubu = await s.invoke("connection_save", { id: null, input: base("ubuntu2404", "127.0.0.1", 2202, { groupId: prod.id }) });
  const bb = await s.invoke("connection_save", { id: null, input: base("busybox", "127.0.0.1", 2206, { groupId: web.id }) });
  const knock = KNOCK ? await s.invoke("connection_save", { id: null, input: base("knock-lab", KNOCK, 22) }) : null;
  await s.exec("location.reload()");
  await sleep(1500);
  check(await s.hasText("WorkShell está bloqueado", 5000) === false, "still unlocked after reload");

  // Remember the test servers' keys once (as a user answering the prompt).
  for (const c of [deb, ubu, bb]) {
    await s.exec("window.__TAURI_INTERNALS__.invoke('connection_test', { id: arguments[0], attemptId: 'warm-' + arguments[0] })", [c.id]);
    await acceptHostKeys(2500);
  }

  console.log("2. Port knocking tab");
  await go("#/connections");
  if (knock) {
    await s.click(await s.css(`[data-connection-row='${knock.id}']`));
    await s.click(await s.button("Editar"));
    await s.click(await s.xpath("//button[@role='tab' and normalize-space()='Port knocking']"));
    await s.click(await s.xpath("//label[contains(normalize-space(), 'Enviar una secuencia de llamadas')]/input"));
    await s.click(await s.button("Añadir puerto"));
    await s.click(await s.button("Añadir puerto"));
    await setValue(await s.css("input[aria-label='Puerto de la llamada 1']"), "7000");
    await setValue(await s.css("input[aria-label='Puerto de la llamada 2']"), "8000");
    await setValue(await s.css("select[aria-label='Protocolo de la llamada 2']"), "udp");
    await setValue(await s.css("input[aria-label='Puerto de la llamada 3']"), "9000");
    await setValue(await field("Pausa entre llamadas (ms)"), "150");
    await sleep(300);
    await s.shot("p9-01-knocking-tab");
    await axe("port knocking tab");
    await s.click(await s.button("Probar la secuencia"));
    check(await s.hasText("El puerto SSH se abrió tras la secuencia", 20_000), "manual knock test: port opened");
    await s.exec("const p = [...document.querySelectorAll('[aria-live=polite] p')].pop(); p && p.scrollIntoView({ block: 'center' });");
    await sleep(300);
    await s.shot("p9-02-knocking-test");
    await s.click(await s.button("Guardar"));
    await sleep(800);
    const saved = await s.invoke("connection_get", { id: knock.id });
    check(saved.portKnocking?.enabled === true && saved.portKnocking.steps.map((x) => `${x.port}/${x.protocol}`).join(",") === "7000/tcp,8000/udp,9000/tcp", "knocking saved with TCP 7000, UDP 8000, TCP 9000");
    check(await s.hasText("Activado (3 puertos)"), "detail shows port knocking on");
    await s.shot("p9-03-knocking-detail");
    // Wait until knockd closes the port again (cmd_timeout 30 s), then test.
    await sleep(31_000);
    await s.click(await s.button("Probar"));
    await acceptHostKeys(6000);
    check(await s.hasText("La conexión funciona", 30_000), "connection test through port knocking works");
    check(await s.hasText("Port knocking"), "test shows the port knocking step");
    await s.shot("p9-04-knocking-connection-test");
    await s.click(await s.button("Cerrar"));
  } else {
    console.log("  (knock server not given: port knocking UI steps skipped)");
  }

  console.log("3. Bulk command");
  await go("#/bulk");
  check(await s.hasText("Operaciones masivas"), "section in the sidebar and header");
  await s.shot("p9-05-bulk-empty");
  await axe("bulk operations page");
  check((await s.invoke("bulk_runs_list")).length === 0, "selecting nothing ran nothing");
  await s.click(await s.css("input[aria-label='Grupo completo Producción']"));
  await s.click(await s.xpath("//label[contains(normalize-space(), 'busybox')]/input"));
  check(await s.hasText("3 servidores seleccionados"), "group + single server = 3 servers");
  check((await s.invoke("bulk_runs_list")).length === 0, "selecting servers runs nothing");
  const cmdBox = await s.css("textarea");
  await setValue(cmdBox, "rm -rf /tmp/nada-que-borrar");
  check(await s.hasText("Este comando parece destructivo"), "destructive command warning");
  await s.shot("p9-06-bulk-destructive-warning");
  await setValue(cmdBox, `n=$(cat /etc/sshm-test-name); echo "servidor: $n"; echo "aviso en $n" >&2; [ "$n" != busybox ]`);
  await sleep(300);
  await s.shot("p9-07-bulk-command-ready");
  await s.click(await s.button("Revisar y ejecutar en 3 servidores…"));
  check(await s.hasText("¿Ejecutar el comando en 3 servidores?"), "confirmation dialog");
  check(await s.hasText("grupo sensible"), "sensitive group warning");
  const run3 = await s.button("Ejecutar en 3 servidores");
  check((await s.enabled(run3)) === false, "run disabled until the count is typed");
  await s.shot("p9-08-bulk-confirm");
  await axe("bulk command confirmation");
  await s.type(await field("Escribe el número de servidores (3) para confirmar"), "3");
  await s.click(run3);
  const r1 = await waitRun();
  const st = Object.fromEntries(r1.items.map((i) => [i.label.split(" ")[0], i]));
  check(st.debian13?.state === "completed" && st.debian13.exitCode === 0 && st.debian13.stdout.trim() === "servidor: debian13", "debian13 completed with its own output");
  check(st.ubuntu2404?.state === "completed" && st.ubuntu2404.stderr.trim() === "aviso en ubuntu2404", "ubuntu2404 completed, stderr separated");
  check(st.busybox?.state === "failed" && st.busybox.exitCode === 1, "busybox failed on its own (exit code 1)");
  await sleep(600);
  for (const b of await s.all("button[aria-label^='Mostrar detalles de']")) await s.click(b);
  await sleep(300);
  check(await s.hasText("2 de 3 servidores completados"), "summary never claims a global success");
  await s.shot("p9-09-bulk-results");

  console.log("4. Cancel a running command");
  await setValue(await s.css("textarea"), "sleep 60");
  await s.click(await s.button("Revisar y ejecutar en 3 servidores…"));
  await s.type(await field("Escribe el número de servidores (3) para confirmar"), "3");
  await s.click(await s.button("Ejecutar en 3 servidores"));
  await sleep(4000);
  await s.shot("p9-10-bulk-running");
  await s.click(await s.button("Cancelar"));
  const r2 = await waitRun(20_000);
  check(r2.cancelled && r2.items.every((i) => i.state === "cancelled"), "every server cancelled");

  console.log("5. Bulk upload and download");
  const local = join(root, "envio");
  mkdirSync(join(local, "carpeta"), { recursive: true });
  writeFileSync(join(local, "config.txt"), "version 1\n");
  writeFileSync(join(local, "carpeta", "dentro.txt"), "anidado\n");
  await s.click(await s.xpath("//button[@role='tab' and contains(normalize-space(), 'Enviar archivos')]"));
  await setValue(await s.css("textarea"), `${join(local, "config.txt")}\n${join(local, "carpeta")}`);
  await setValue(await field("Carpeta de destino remota"), `/tmp/${TAG}`);
  await setValue(await s.xpath("//label[contains(normalize-space(), 'Si un archivo ya existe')]/select"), "rename");
  await sleep(300);
  await s.shot("p9-11-bulk-upload-form");
  await s.click(await s.button("Revisar y enviar a 3 servidores…"));
  await s.type(await field("Escribe el número de servidores (3) para confirmar"), "3");
  await s.shot("p9-12-bulk-upload-confirm");
  await s.click(await s.button("Enviar a 3 servidores"));
  const up = await waitRun();
  const tl = await s.invoke("transfers_list");
  const upStates = up.items.flatMap((i) => i.transferIds.map((t) => tl.find((x) => x.id === t)?.state));
  check(upStates.length === 3 && upStates.every((x) => x === "completed"), `upload completed on every server (${upStates.join(", ")})`);
  await sleep(500);
  await s.shot("p9-13-bulk-upload-results");

  const dl = join(root, "descargas");
  mkdirSync(dl);
  await s.click(await s.xpath("//button[@role='tab' and contains(normalize-space(), 'Descargar archivos')]"));
  await setValue(await s.css("textarea"), `/tmp/${TAG}/config.txt\n/tmp/${TAG}/carpeta`);
  await setValue(await field("Carpeta local"), dl);
  await sleep(300);
  await s.shot("p9-14-bulk-download-form");
  await s.click(await s.button("Revisar y descargar de 3 servidores…"));
  await s.type(await field("Escribe el número de servidores (3) para confirmar"), "3");
  await s.click(await s.button("Descargar de 3 servidores"));
  await waitRun();
  for (const n of ["debian13", "ubuntu2404", "busybox"]) {
    const a = join(dl, n, "config.txt");
    const b = join(dl, n, "carpeta", "dentro.txt");
    check(existsSync(a) && readFileSync(a, "utf8") === "version 1\n" && existsSync(b), `downloaded into its own folder: ${n}`);
  }
  await sleep(500);
  await s.shot("p9-15-bulk-download-results");

  console.log("6. History and logs");
  // Clean up the remote test folder (a destructive command: typed count).
  await s.invoke("bulk_command_start", { input: { connectionIds: [deb.id, ubu.id, bb.id], command: `rm -rf /tmp/${TAG}; echo --password=E2eSecret123 >/dev/null`, concurrency: 3, timeoutSecs: 60, confirmCount: 3 } });
  await waitRun();
  await go("#/history");
  await sleep(800);
  check(await s.hasText("Comando masivo terminado"), "history shows bulk operations");
  if (knock) check(await s.hasText("Port knocking correcto"), "history shows port knocking");
  await s.shot("p9-16-history");
  const text = filesUnder(join(root, "state")).concat(filesUnder(join(root, "cache"))).map((f) => readFileSync(f, "latin1")).join("\n");
  check(!text.includes("E2eSecret123") && !text.includes("sshm-test-name") && !text.includes(TAG), "no command text or secret in plain-text logs");
  const db = filesUnder(join(root, "data")).map((f) => readFileSync(f, "latin1")).join("\n");
  check(!db.includes("E2eSecret123") && !db.includes("sshm-test-name"), "no command text in the data folder (encrypted)");

  await s.end();
  console.log(failures() ? `\n${failures()} check(s) FAILED` : "\nAll Phase 9 E2E checks passed");
  process.exit(failures() ? 1 : 0);
}

main().catch(async (e) => {
  console.error(e);
  try {
    await s?.shot("p9-error");
  } catch {
    /* ignore */
  }
  process.exit(2);
});
