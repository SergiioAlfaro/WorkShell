#!/usr/bin/env node
// Phase 7 end-to-end checks through the real window (tauri-driver + WebKitWebDriver):
//   1. axe-core (WCAG 2.1/2.2 A and AA) on every screen and main dialog, both themes;
//   2. keyboard: every Tab stop shows a visible focus ring; F1 and Ctrl+, work;
//   3. settings and the Dashboard layout survive a restart;
//   4. terminal preferences reach xterm immediately;
//   5. encrypted backup and connection export (SSHM_E2E_EXPORT_DIR, no dialog);
//   6. every screen in Basque and French at 1024×640 with nothing cut off.
//
// Usage: xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/phase7.mjs [binary]
// Needs the test SSH servers (test/ssh-servers) on 127.0.0.1:2201.
// Writes screenshots and $SSHM_E2E_SHOTS/phase7.json (axe results, cut-off report).

import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const AXE = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
const K = { tab: "", ctrl: "", f1: "", esc: "", shift: "" };

const root = mkdtempSync(join(tmpdir(), "sshm-e2e-p7-"));
const exportDir = join(root, "exports");
mkdirSync(exportDir, { mode: 0o700 });
const env = {
  ...process.env,
  SSHM_DATA_DIR: join(root, "data"),
  SSHM_STATE_DIR: join(root, "state"),
  SSHM_CACHE_DIR: join(root, "cache"),
  SSHM_E2E_EXPORT_DIR: exportDir,
  LANGUAGE: "en",
  LANG: "en_US.UTF-8",
};
const { check, failures } = setup({ app: APP, shots: SHOTS, env });
const report = { axe: {}, focus: {}, cuts: {} };
let s;

const PAGES = [
  ["dashboard", "#/"],
  ["connections", "#/connections"],
  ["transfer", "#/transfer"],
  ["terminal", "#/terminal"],
  ["monitor", "#/monitor"],
  ["history", "#/history"],
  ["settings", "#/settings"],
  ["help", "#/help"],
];

/** Picks an option the way a user would, without depending on where it is drawn. */
function choose(setting, value) {
  return s.exec(`const el = document.querySelector('select[data-setting=' + arguments[0] + ']');
    el.scrollIntoView({ block: 'center' });
    Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, arguments[1]);
    el.dispatchEvent(new Event('change', { bubbles: true }));`, [setting, value]);
}

async function go(hash) {
  await s.exec("location.hash = arguments[0]", [hash]);
  await sleep(900);
}

/** Runs axe on the current document and returns the violations. */
async function axe(name) {
  const loaded = await s.exec("return typeof window.axe === 'object'");
  if (!loaded) await s.exec(`${AXE}\nreturn true;`);
  const v = await s.execAsync(`
    const r = await window.axe.run(document, {
      runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"] },
      resultTypes: ["violations"],
    });
    return r.violations.map((x) => ({ id: x.id, impact: x.impact, help: x.help,
      nodes: x.nodes.slice(0, 5).map((n) => ({ target: n.target.join(" "), summary: (n.failureSummary || "").slice(0, 300) })) }));`);
  report.axe[name] = v;
  for (const x of v) console.log(`    · ${x.id} (${x.impact}): ${x.help}\n${x.nodes.map((n) => `        ${n.target}\n          ${n.summary.replace(/\n/g, " ")}`).join("\n")}`);
  check(v.length === 0, `axe: ${name} has no WCAG A/AA violations${v.length ? ` (${v.map((x) => x.id).join(", ")})` : ""}`);
}

/** Tabs through the first stops and checks each one shows a focus ring. */
async function focusWalk(name, stops = 25) {
  await s.exec("document.activeElement && document.activeElement.blur(); window.focus(); document.body.focus();");
  // A headless Wayland compositor never gives the window keyboard focus, so
  // nothing can match :focus-visible there: the walk is only meaningful on X11
  // or a real desktop.
  if (!(await s.exec("return document.hasFocus()"))) {
    console.log(`    (keyboard walk on ${name} skipped: the window has no keyboard focus in this session)`);
    report.focus[name] = { skipped: "no keyboard focus" };
    return;
  }
  const seen = [];
  const bad = [];
  for (let i = 0; i < stops; i++) {
    await s.keys(K.tab);
    await sleep(60);
    const f = await s.exec(`const e = document.activeElement;
      if (!e || e === document.body) return null;
      const cs = getComputedStyle(e);
      const ring = (cs.outlineStyle !== 'none' && parseFloat(cs.outlineWidth) > 0) || (cs.boxShadow && cs.boxShadow !== 'none');
      const r = e.getBoundingClientRect();
      const label = (e.getAttribute('aria-label') || e.textContent || e.getAttribute('name') || e.tagName).trim().slice(0, 40);
      return { tag: e.tagName.toLowerCase(), label, ring, visible: r.width > 0 && r.height > 0, inTerm: !!e.closest('.xterm') };`);
    if (!f) continue;
    if (f.inTerm) break; // xterm keeps Tab for the shell, as it must
    seen.push(`${f.tag}:${f.label}`);
    if (!f.ring || !f.visible) bad.push(f);
  }
  report.focus[name] = { stops: seen.length, bad };
  check(seen.length > 0, `keyboard: ${name} is reachable with Tab (${seen.length} stops)`);
  check(bad.length === 0, `keyboard: every focused element on ${name} shows a focus ring${bad.length ? ` (${bad.map((b) => b.tag + ":" + b.label).join("; ")})` : ""}`);
}

/** Elements whose text is clipped without an ellipsis, and horizontal page overflow. */
function cutOff() {
  return s.exec(`
    const out = { pageOverflow: document.documentElement.scrollWidth > innerWidth + 1, clipped: [], ellipsis: 0 };
    for (const el of document.querySelectorAll('body *')) {
      if (el.closest('.xterm') || el.closest('[aria-hidden=true]')) continue;
      const r = el.getBoundingClientRect();
      if (r.width <= 1 || r.height <= 1) continue; // empty or visually hidden (sr-only)
      const cs = getComputedStyle(el);
      const hasText = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
      if (!hasText) continue;
      const hidden = cs.overflowX === 'hidden' || cs.overflowX === 'clip';
      if (hidden && el.scrollWidth > el.clientWidth + 1) {
        if (cs.textOverflow === 'ellipsis') { out.ellipsis++; if (!el.title && !el.closest('[title]')) out.clipped.push({ text: el.textContent.trim().slice(0, 60), kind: 'ellipsis-no-title' }); }
        else out.clipped.push({ text: el.textContent.trim().slice(0, 60), kind: 'clipped' });
      }
      // Text that spills out of a fixed-height control (buttons, tabs).
      if (/^(BUTTON|A)$/.test(el.tagName) && el.scrollHeight > el.clientHeight + 2 && cs.overflowY !== 'visible') out.clipped.push({ text: el.textContent.trim().slice(0, 60), kind: 'vertical' });
    }
    // Native selects truncate their value silently: measure the chosen option.
    const ctx = document.createElement('canvas').getContext('2d');
    for (const el of document.querySelectorAll('select')) {
      const r = el.getBoundingClientRect();
      if (!r.width || !el.selectedOptions[0]) continue;
      const cs = getComputedStyle(el);
      ctx.font = cs.fontWeight + ' ' + cs.fontSize + ' ' + cs.fontFamily;
      const room = el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight) - 20; // arrow
      const text = el.selectedOptions[0].textContent.trim();
      if (ctx.measureText(text).width > room) out.clipped.push({ text: text.slice(0, 60), kind: 'select' });
    }
    return out;`);
}

async function openTerminal(conn) {
  await go(`#/connections?id=${conn.id}`);
  await s.click(await s.button("Open terminal"));
  const end = Date.now() + 20_000;
  while (Date.now() < end) {
    for (const b of await s.all("[role=dialog] button")) if ((await s.text(b)) === "Accept and remember") await s.click(b);
    const st = await s.exec("const v = document.querySelector('[data-terminal-key]:not(.invisible)'); return v && v.dataset.terminalStatus");
    if (st === "running") return true;
    await sleep(200);
  }
  return false;
}
const termData = (k) => s.exec("const v = document.querySelector('[data-terminal-key]:not(.invisible)'); return v ? v.dataset[arguments[0]] ?? null : null;", [k]);

async function unlock() {
  await s.type(await s.css("input[type=password]", 30_000), PASSWORD);
  await s.click(await s.button("Unlock"));
  await s.css("a[href='#/connections']", 20_000);
  await sleep(800);
}

async function main() {
  console.log(`App: ${APP}\nData: ${root}`);
  await waitDriver();
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1280, height: 820 });

  console.log("1. Onboarding screens (axe)");
  await axe("welcome");
  await s.click(await s.button("Continue"));
  await axe("explain");
  await s.click(await s.button("Continue"));
  const [p1, p2] = await s.all("input[type=password]");
  await s.type(p1, PASSWORD);
  await s.type(p2, PASSWORD);
  await axe("create-password");
  await s.click(await s.css("input[type=checkbox]"));
  await s.click(await s.button("Create and continue"));
  check(await s.hasText("Create your first connection", 20_000), "vault created");

  const group = await s.invoke("group_save", { id: null, input: { name: "Production", description: "", color: "red", isSensitive: true } });
  const conns = [];
  for (const [name, port, sensitive] of [["web-debian", 2201, true], ["app-ubuntu", 2202, false]]) {
    conns.push(
      await s.invoke("connection_save", {
        id: null,
        input: {
          name, host: "127.0.0.1", port, username: "alice", description: "Phase 7 test server", groupId: sensitive ? group.id : null,
          authMethods: ["password"], keyPath: null, password: { action: "set", value: "alice-test-password" },
          passphrase: { action: "keep" }, jumpConnectionId: null, transferProtocol: "sftp",
          options: { connectTimeoutSecs: 15, keepaliveSecs: 30, compression: false, legacyAlgorithms: false }, isFavorite: true,
        },
      }),
    );
  }
  await s.exec("location.reload()");
  await s.css("a[href='#/connections']", 20_000);
  // Use the stored ids (whatever connection_save returns).
  const listed = await s.invoke("connections_list");
  const flat = (Array.isArray(listed) ? listed : listed.connections ?? []).map((c) => c.connection ?? c);
  for (let i = 0; i < conns.length; i++) conns[i] = flat.find((c) => c.name === ["web-debian", "app-ubuntu"][i]);
  check(conns.every((c) => c && typeof c.id === "string"), "connections stored");

  console.log("2. Terminal preferences reach xterm");
  check(await openTerminal(conns[0]), "terminal open on web-debian");
  await go("#/settings");
  for (const [setting, value] of [["terminalFontSize", "18"], ["terminalCursor", "bar"], ["terminalScrollback", "10000"], ["terminalTheme", "light"]]) {
    await choose(setting, value);
    await sleep(250);
  }
  await go("#/terminal");
  await sleep(500);
  check((await termData("fontSize")) === "18", `font size applied (${await termData("fontSize")})`);
  check((await termData("cursorStyle")) === "bar", `cursor style applied (${await termData("cursorStyle")})`);
  check((await termData("scrollback")) === "10000", `scrollback applied (${await termData("scrollback")})`);
  const bg = await termData("termBg");
  check(/^#f|^#e|^#fff/i.test(bg ?? ""), `light terminal colours while the app is dark/light (${bg})`);
  await s.shot("p7-01-terminal-prefs");

  console.log("3. Keyboard shortcuts");
  await go("#/");
  await s.keys(K.f1);
  await sleep(500);
  check((await s.exec("return location.hash")).startsWith("#/help"), "F1 opens help");
  check(await s.hasText("Keyboard shortcuts"), "help lists the shortcuts");
  await s.chord([K.ctrl], ",");
  await sleep(500);
  check((await s.exec("return location.hash")).startsWith("#/settings"), "Ctrl+, opens settings");
  await go("#/terminal");
  await s.exec("const v = document.querySelector('[data-terminal-key]:not(.invisible)'); v && v.querySelector('textarea').focus();");
  await s.keys(K.f1);
  await sleep(500);
  check((await s.exec("return location.hash")).startsWith("#/terminal"), "F1 inside a terminal stays with the terminal");

  console.log("4. Dashboard layout");
  await go("#/");
  await s.click(await s.css("[data-dashboard-customize]"));
  await sleep(300);
  await s.click(await s.css("[data-card=recent_activity] [data-card-action=hide]"));
  await sleep(300);
  await s.click(await s.css("[data-card=favorites] [data-card-action=up]"));
  await sleep(300);
  const order = () => s.exec("return [...document.querySelectorAll('[data-card]')].map((e) => e.dataset.card)");
  const before = await order();
  check(!before.includes("recent_activity"), "card hidden");
  check(before.indexOf("favorites") < before.indexOf("active_sessions"), `card moved up (${before.join(",")})`);
  await axe("dashboard-customize");
  await s.shot("p7-02-dashboard-customize");
  await s.click(await s.css("[data-dashboard-customize]"));

  console.log("5. Backup and export");
  await go("#/settings");
  await s.exec("document.querySelector('[data-data-backup]').click()");
  check(await s.hasText("Backup created", 20_000), "backup reported");
  await s.exec("document.querySelector('[data-data-export]').click()");
  check(await s.hasText("2 connections exported", 20_000), "export reported");
  const items = readdirSync(exportDir);
  const backupDir = items.map((n) => join(exportDir, n)).find((p) => statSync(p).isDirectory());
  check(!!backupDir && existsSync(join(backupDir, "README.txt")), `backup folder with README (${items.join(", ")})`);
  if (backupDir) {
    check((statSync(backupDir).mode & 0o777) === 0o700, "backup folder is 0700");
    const files = readdirSync(backupDir);
    check(files.some((f) => f === "workshell.db"), `backup has the database (${files.join(", ")})`);
    const db = files.find((f) => f === "workshell.db");
    if (db) {
      const head = readFileSync(join(backupDir, db)).subarray(0, 16).toString("latin1");
      check(!head.startsWith("SQLite format 3"), "backup database is encrypted (no plain SQLite header)");
      check(!readFileSync(join(backupDir, db)).includes("alice-test-password"), "backup does not contain the saved password in clear");
    }
  }
  const json = items.find((n) => n.endsWith(".json"));
  if (json) {
    const text = readFileSync(join(exportDir, json), "utf8");
    check(!/alice-test-password|"password"\s*:\s*"/.test(text) && text.includes("web-debian"), "export has the connections and no secrets");
    check((statSync(join(exportDir, json)).mode & 0o777) === 0o600, "export file is 0600");
  } else check(false, "export file written");

  console.log("6. Settings persist across a restart");
  await choose("monitorIntervalSeconds", "5");
  await s.click(await s.css("input[data-setting=notifyTransfers]"));
  await sleep(400);
  await s.end();
  await sleep(1000);
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1280, height: 820 });
  await unlock();
  const after = await order();
  check(JSON.stringify(after) === JSON.stringify(before), `dashboard layout kept after restart (${after.join(",")})`);
  await go("#/settings");
  check((await s.exec("return document.querySelector('select[data-setting=terminalFontSize]').value")) === "18", "terminal font size kept");
  check((await s.exec("return document.querySelector('select[data-setting=monitorIntervalSeconds]').value")) === "5", "monitor interval kept");
  check((await s.exec("return document.querySelector('input[data-setting=notifyTransfers]').checked")) === false, "notification choice kept");
  await go("#/");
  await s.click(await s.css("[data-dashboard-customize]"));
  await s.click(await s.css("[data-dashboard-reset]"));
  await sleep(300);
  check((await order()).length === 9, "reset brings back every card");
  await s.click(await s.css("[data-dashboard-customize]"));

  console.log("7. Accessibility audit of every screen, both themes");
  check(await openTerminal(conns[1]), "terminal open on app-ubuntu (for the terminal and monitor screens)");
  await go("#/transfer");
  await sleep(500);
  for (const theme of ["light", "dark"]) {
    await go("#/settings");
    await s.click(await s.button(theme === "light" ? "Light" : "Dark"));
    await sleep(400);
    check((await s.exec("return document.documentElement.dataset.theme")) === theme, `${theme} theme applied`);
    for (const [name, hash] of PAGES) {
      await go(hash);
      await axe(`${name}-${theme}`);
      if (theme === "light") await focusWalk(name);
      await s.shot(`p7-axe-${name}-${theme}`);
    }
    await go(`#/connections?id=${conns[0].id}`);
    await s.click(await s.button("New connection"));
    await sleep(500);
    await axe(`connection-form-${theme}`);
    await s.keys(K.esc);
    await sleep(300);
    await go("#/history");
    const cmdTab = await s.xpath("//*[@role='tab' and normalize-space()='Commands']").catch(() => null);
    if (cmdTab) {
      await s.click(cmdTab);
      await sleep(400);
      await axe(`history-commands-${theme}`);
    }
  }
  await s.click(await s.button("Lock"));
  await s.css("input[type=password]", 10_000);
  await axe("unlock");

  console.log("8. Spanish, Basque and French at 1024×640: nothing cut off");
  await unlock();
  await s.setWindowRect({ width: 1024, height: 640 });
  await sleep(500);
  for (const lang of ["es", "eu", "fr"]) {
    await go("#/settings");
    await s.click(await s.css(`option[value='${lang}']`));
    await sleep(800);
    {
      for (const [name, hash] of PAGES) {
        await go(hash);
        const c = await cutOff();
        report.cuts[`${lang}-${name}`] = c;
        const real = c.clipped.filter((x) => x.kind !== "ellipsis-no-title");
        for (const x of c.clipped) console.log(`    · ${x.kind}: ${x.text}`);
        check(!c.pageOverflow && real.length === 0, `${lang}: ${name} fits at 1024×640${c.pageOverflow ? " (page scrolls sideways)" : ""}${real.length ? ` (${real.length} clipped)` : ""}`);
        await s.shot(`p7-${lang}-${name}`);
      }
    }
  }
  await go("#/settings");
  await s.click(await s.css("option[value='en']"));
  await s.end();

  writeFileSync(join(SHOTS, "phase7.json"), JSON.stringify(report, null, 2));
  console.log(failures() ? `\n${failures()} check(s) FAILED` : "\nAll Phase 7 checks passed");
  process.exit(failures() ? 1 : 0);
}

main().catch(async (e) => {
  console.error(e);
  await s?.shot("p7-error").catch(() => {});
  console.error(await s?.exec("return location.hash + ' | ' + document.body.innerText.slice(0, 400)").catch(() => ""));
  writeFileSync(join(SHOTS, "phase7.json"), JSON.stringify(report, null, 2));
  process.exit(1);
});
