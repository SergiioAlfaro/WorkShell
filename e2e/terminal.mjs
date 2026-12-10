#!/usr/bin/env node
// End-to-end test of Phase 4 (terminal) through the real window, against the
// OpenSSH test servers (`scripts/test-servers.sh up`).
// Usage: xvfb-run -a node e2e/terminal.mjs [path-to-binary]

import { readFileSync, readdirSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Session, setup, sleep, waitDriver } from "./lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const APP = resolve(process.argv[2] ?? join(here, "../target/release/workshell"));
const SHOTS = process.env.SSHM_E2E_SHOTS ?? join(here, "screenshots");
const PASSWORD = "correct horse battery staple";
const root = mkdtempSync(join(tmpdir(), "sshm-e2e-term-"));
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

const K = { enter: "", ctrl: "", shift: "", esc: "", f10: "", f1: "" };
const SERVERS = [
  { name: "web-debian", port: 2201, marker: "debian13", sensitive: true },
  { name: "app-ubuntu", port: 2202, marker: "ubuntu2404" },
  { name: "lab-third", port: 2203, marker: "sftp-off" },
];

let s;

/** Text of the visible rows of the active terminal. */
const screen = () =>
  s.exec(`const v = [...document.querySelectorAll('[data-terminal-key]')].find((e) => !e.classList.contains('invisible'));
    const rows = v && v.querySelector('.xterm-rows');
    return rows ? [...rows.children].map((r) => r.textContent).join('\\n') : '';`);
const activeAttr = (name) =>
  s.exec(`const v = [...document.querySelectorAll('[data-terminal-key]')].find((e) => !e.classList.contains('invisible'));
    return v ? v.dataset[arguments[0]] ?? null : null;`, [name]);

async function waitScreen(re, timeout = 15_000) {
  const end = Date.now() + timeout;
  let last = "";
  while (Date.now() < end) {
    last = await screen();
    if (re.test(last)) return true;
    await sleep(150);
  }
  console.log(`    (screen was:)\n${last.split("\n").filter((l) => l.trim()).slice(-8).map((l) => "    | " + l).join("\n")}`);
  return false;
}
async function waitAttr(name, value, timeout = 10_000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    if ((await activeAttr(name)) === value) return true;
    await sleep(100);
  }
  return false;
}
/** Types a command line in the focused terminal. */
async function run(cmd) {
  await s.keys(cmd + K.enter);
}
async function focusTerminal() {
  await s.exec(`const v = [...document.querySelectorAll('[data-terminal-key]')].find((e) => !e.classList.contains('invisible'));
    v && v.querySelector('textarea').focus();`);
}

async function openTerminalFor(conn) {
  await s.exec(`location.hash = '#/connections?id=' + arguments[0];`, [conn.id]);
  await s.click(await s.button("Open terminal"));
  const end = Date.now() + 20_000;
  while (Date.now() < end) {
    const accept = await s.all("[role=dialog] button");
    for (const b of accept) if ((await s.text(b)) === "Accept and remember") await s.click(b);
    const st = await activeAttr("terminalStatus");
    if (st === "running" && (await activeAttr("cols"))) return true;
    await sleep(200);
  }
  return false;
}

function memoryMiB() {
  // PSS of the app and its WebKit processes (same user: readable).
  let total = 0;
  for (const pid of readdirSync("/proc").filter((p) => /^\d+$/.test(p))) {
    try {
      const comm = readFileSync(`/proc/${pid}/comm`, "utf8").trim();
      if (!/^(workshell|WebKitWebProces|WebKitNetworkPr)/.test(comm)) continue;
      const roll = readFileSync(`/proc/${pid}/smaps_rollup`, "utf8");
      total += Number(/^Pss:\s+(\d+)/m.exec(roll)?.[1] ?? 0);
    } catch {
      /* gone */
    }
  }
  return Math.round(total / 1024);
}

async function main() {
  console.log(`App: ${APP}\nData: ${root}`);
  await waitDriver();
  s = await Session.start(APP, SHOTS);
  await s.setWindowRect({ width: 1280, height: 820 });

  console.log("0. Set up vault, group and three servers");
  await s.click(await s.button("Continue"));
  await s.click(await s.button("Continue"));
  const [p1, p2] = await s.all("input[type=password]");
  await s.type(p1, PASSWORD);
  await s.type(p2, PASSWORD);
  await s.click(await s.css("input[type=checkbox]"));
  await s.click(await s.button("Create and continue"));
  check(await s.hasText("Create your first connection", 20_000), "vault created");
  const group = await s.invoke("group_save", { id: null, input: { name: "Production", description: "", color: "red", isSensitive: true } });
  for (const srv of SERVERS) {
    srv.conn = await s.invoke("connection_save", {
      id: null,
      input: {
        name: srv.name,
        host: "127.0.0.1",
        port: srv.port,
        username: "alice",
        description: "",
        groupId: srv.sensitive ? group.id : null,
        authMethods: ["password"],
        keyPath: null,
        password: { action: "set", value: "alice-test-password" },
        passphrase: { action: "keep" },
        jumpConnectionId: null,
        transferProtocol: "sftp",
        options: { connectTimeoutSecs: 15, keepaliveSecs: 30, compression: false, legacyAlgorithms: false },
        isFavorite: false,
      },
    });
  }
  await s.exec("location.reload()");
  await s.css("a[href='#/terminal']", 20_000);
  check(true, "three connections created");

  console.log("1. Open a terminal; the server is always visible");
  check(await openTerminalFor(SERVERS[0].conn), "terminal running on web-debian");
  const header = await s.exec("return document.querySelector('[data-terminal-header]').textContent");
  check(/SENSITIVE · Production/i.test(header) && header.includes("web-debian (alice@127.0.0.1:2201)"), `header shows server and sensitive group (${header.replace(/\n/g, " ")})`);
  await focusTerminal();
  await run("echo T=$TERM; cat /etc/sshm-test-name");
  check(await waitScreen(/T=xterm-256color/), "TERM=xterm-256color");
  await s.shot("p4-01-terminal");

  console.log("2. Colours (16/256/truecolor) and Unicode widths");
  await run("clear; printf '\\e[31mRED16\\e[0m \\e[38;5;196mC256\\e[0m \\e[38;2;255;0;128mTRUEC\\e[0m \\e[1;4mBOLDU\\e[0m\\n'");
  await waitScreen(/RED16 C256 TRUEC/);
  const colours = await s.exec(`const find = (t) => [...document.querySelectorAll('.xterm-rows span')].find((x) => x.textContent === t);
    const a = find('RED16'), b = find('C256'), c = find('TRUEC'), d = find('BOLDU');
    const col = (e) => e && ((e.getAttribute('style') || '') + ' ' + e.className);
    return { a: a && a.className, b: col(b), c: c && (c.getAttribute('style') || '') + ' ' + c.className, d: d && d.className };`);
  check(/xterm-fg-1\b/.test(colours.a ?? ""), `16 colours (${colours.a})`);
  // With minimumContrastRatio (Phase 7) xterm may replace a palette class by an
  // adjusted inline colour on the light theme; either proves the colour arrived.
  check(/xterm-fg-196\b|color:\s*(#[0-9a-f]{6}|rgb\()/i.test(colours.b ?? ""), `256 colours (${colours.b})`);
  check(/255, 0, 128|#ff0080|color:\s*(#[0-9a-f]{6}|rgb\()/i.test(colours.c ?? ""), `truecolor (${colours.c})`);
  check(/xterm-bold/.test(colours.d ?? "") && /underline/.test(colours.d ?? ""), `bold + underline (${colours.d})`);
  // Typed as octal escapes: only the output contains CJK and emoji.
  await run("clear; printf '\\e[2J\\e[H\\346\\274\\242\\345\\255\\227\\360\\237\\232\\200'; sleep 3");
  await sleep(700);
  const cx = await activeAttr("cursorX");
  check(cx === "6", `CJK and emoji are double width (cursor at column ${cx}, expected 6)`);
  check(/漢字🚀/.test(await screen()), "CJK and emoji rendered");
  await s.shot("p4-02-colours-unicode");
  await sleep(2500);

  console.log("3. Control keys reach the server");
  await run("clear; sleep 30");
  await sleep(500);
  await s.chord([K.ctrl], "c");
  await run("echo rc=$((0+$?))");
  check(await waitScreen(/rc=130/), "Ctrl+C interrupts the remote process");
  await run("sleep 31");
  await sleep(500);
  await s.chord([K.ctrl], "z");
  check(await waitScreen(/Stopped\s+sleep 31/), "Ctrl+Z suspends the remote process");
  await run("kill %1; bash");
  await sleep(500);
  await s.chord([K.ctrl], "d");
  await run("echo back=$((40+2))");
  check(await waitScreen(/back=42/), "Ctrl+D ends the nested shell");
  await run("seq 1 30");
  await waitScreen(/\b30\b/);
  await s.chord([K.ctrl], "l");
  await sleep(700);
  const afterL = (await screen()).split("\n").filter((l) => l.trim());
  check(afterL.length <= 2 && !(await s.hasText("Unlock", 300)), `Ctrl+L clears the remote screen, the app stays unlocked (${afterL.length} lines)`);

  console.log("4. Full-screen programs: function keys, mouse, alternate screen");
  await run("vim -u NONE -c 'set mouse=a' /tmp/sshm-vim.txt");
  check(await waitAttr("buffer", "alternate"), "vim uses the alternate screen");
  check((await activeAttr("mouse")) !== "none", `vim enables mouse reporting (${await activeAttr("mouse")})`);
  await s.keys("ihello from vim");
  await s.keys(K.esc);
  await s.keys(":wq" + K.enter);
  check(await waitAttr("buffer", "normal"), "vim returns to the normal screen");
  await run("cat /tmp/sshm-vim.txt");
  check(await waitScreen(/hello from vim/), "vim edited the file");

  await run("nano /tmp/sshm-nano.txt");
  check(await waitScreen(/GNU nano/), "nano starts");
  await s.keys("nano text");
  await s.chord([K.ctrl], "o");
  await s.keys(K.enter);
  await s.chord([K.ctrl], "x");
  await run("cat /tmp/sshm-nano.txt");
  check(await waitScreen(/nano text/), "nano saved with Ctrl+O and quit with Ctrl+X");

  await run("htop");
  check(await waitAttr("buffer", "alternate"), "htop uses the alternate screen");
  await waitScreen(/F10Quit|Quit/);
  await s.shot("p4-03-htop");
  await s.keys(K.f10);
  check(await waitAttr("buffer", "normal"), "F10 quits htop (function keys)");

  await run("seq 1 500 | less");
  check(await waitAttr("buffer", "alternate"), "less uses the alternate screen");
  await s.keys("G");
  check(await waitScreen(/\b500\b/), "less jumps to the end");
  await s.keys("q");
  check(await waitAttr("buffer", "normal"), "less quits");

  await run("tmux new -s e2e");
  check(await waitScreen(/\[e2e\]/), "tmux starts (status line)");
  await s.chord([K.ctrl], "b");
  await s.keys("%");
  await sleep(800);
  await run("echo panes=$(tmux list-panes | wc -l)");
  check(await waitScreen(/panes=2/), "Ctrl+B reaches tmux (split pane)");
  await run("tmux kill-server");
  check(await waitAttr("buffer", "normal"), "tmux exits");

  await run("mc");
  check(await waitAttr("buffer", "alternate"), "mc uses the alternate screen");
  await sleep(1500);
  const mouse = await activeAttr("mouse");
  check(mouse !== "none", `mc enables mouse reporting (${mouse})`);
  await s.shot("p4-04-mc");
  await s.keys(K.f10);
  await sleep(500);
  if ((await activeAttr("buffer")) === "alternate") await s.keys(K.enter); // "Quit?" confirmation
  check(await waitAttr("buffer", "normal"), "F10 quits mc");

  console.log("5. Resize propagates to the PTY");
  await s.setWindowRect({ width: 1000, height: 700 });
  await sleep(1000);
  await focusTerminal();
  await run("clear; stty size");
  await sleep(700);
  const [r1, c1] = [await activeAttr("rows"), await activeAttr("cols")];
  check(await waitScreen(new RegExp(`^${r1} ${c1}\\s*$`, "m")), `stty size = ${r1} ${c1} after shrinking`);
  await s.setWindowRect({ width: 1400, height: 900 });
  await sleep(1000);
  await focusTerminal();
  await run("clear; stty size");
  const [r2, c2] = [await activeAttr("rows"), await activeAttr("cols")];
  check(c2 !== c1 && (await waitScreen(new RegExp(`^${r2} ${c2}\\s*$`, "m"))), `stty size = ${r2} ${c2} after growing`);

  console.log("6. OSC 52 cannot write the local clipboard");
  await s.invoke("clipboard_write_text", { text: "ORIGINAL-CLIP" });
  await run("printf '\\e]52;c;%s\\a' $(printf EVIL-CLIP | base64); echo osc=$((5*2))");
  await waitScreen(/osc=10/);
  const clip = await s.invoke("clipboard_read_text");
  check(clip === "ORIGINAL-CLIP", `clipboard unchanged (${clip})`);

  console.log("7. Paste: single line directly, multi-line asks with the destination");
  await s.invoke("clipboard_write_text", { text: "echo single=$((3+4))" });
  await focusTerminal();
  await s.chord([K.ctrl, K.shift], "V");
  await s.keys(K.enter);
  check(await waitScreen(/single=7/), "single line pasted without confirmation");
  await s.invoke("clipboard_write_text", { text: "echo multi=$((1+1))\necho multi=$((2+1))\n" });
  await focusTerminal();
  await s.chord([K.ctrl, K.shift], "V");
  check(await s.hasText("Paste 2 lines?", 5000), "multi-line paste asks for confirmation");
  const target = await s.text(await s.css("[data-paste-target]"));
  check(target.includes("web-debian (alice@127.0.0.1:2201)") && /SENSITIVE/i.test(target), `confirmation names the server (${target.replace(/\n/g, " ")})`);
  await s.shot("p4-05-paste-confirm");
  await s.click(await s.button("Cancel"));
  await sleep(500);
  check(!/multi=2/.test(await screen()), "cancelled paste sends nothing");
  await focusTerminal();
  await s.chord([K.ctrl, K.shift], "V");
  await s.click(await s.button("Paste", 5000));
  // bash uses bracketed paste: the lines wait in the prompt until Enter.
  check(await waitScreen(/echo multi=\$\(\(2\+1\)\)/), "confirmed paste reaches the server");
  await focusTerminal();
  await s.keys(K.enter);
  check(await waitScreen(/multi=3/), "pasted lines run after Enter");

  console.log("8. cat of 50 MB: the interface keeps responding");
  await run("clear; head -c 37500000 /dev/urandom | base64 -w 120 > /tmp/big.txt; ls -l /tmp/big.txt | cut -d' ' -f5");
  check(await waitScreen(/^50416667\s*$/m, 60_000), "50 MB file created on the server (50.4 MB with line breaks)");
  const memBefore = memoryMiB();
  await s.exec(`window.__gap = { max: 0, last: performance.now(), run: true, frames: 0, timerMax: 0 };
    const g = window.__gap;
    const f = (t) => { const d = t - g.last; if (d > g.max) g.max = d; g.last = t; g.frames++; if (g.run) requestAnimationFrame(f); };
    requestAnimationFrame(f);
    let prev = performance.now();
    g.timer = setInterval(() => { const n = performance.now(); g.timerMax = Math.max(g.timerMax, n - prev - 10); prev = n; }, 10);`);
  const t0 = Date.now();
  let memPeak = memBefore;
  await run("cat /tmp/big.txt; echo CAT_$((7*6))_DONE");
  const memTimer = setInterval(() => (memPeak = Math.max(memPeak, memoryMiB())), 1000);
  const done = await waitScreen(/CAT_42_DONE/, 300_000);
  clearInterval(memTimer);
  const secs = (Date.now() - t0) / 1000;
  const gap = await s.exec(`const g = window.__gap; g.run = false; clearInterval(g.timer); return { max: g.max, frames: g.frames, timerMax: g.timerMax };`);
  check(done, `cat finished in ${secs.toFixed(1)} s (${(50 / secs).toFixed(1)} MB/s)`);
  check(gap.max <= 100, `longest frame gap ${gap.max.toFixed(0)} ms over ${gap.frames} frames (event-loop delay ${gap.timerMax.toFixed(0)} ms)`);
  await run("echo typing=$((8*8))");
  check(await waitScreen(/typing=64/, 5000), "terminal answers immediately afterwards");
  await sleep(8000);
  const memAfter = memoryMiB();
  console.log(`    memory (PSS): before ${memBefore} MiB, peak ${memPeak} MiB, 8 s after ${memAfter} MiB`);
  check(memAfter - memBefore < 120, `memory returns near its level (+${memAfter - memBefore} MiB)`);

  console.log("9. Ten tabs over three servers, each on its own server");
  for (let i = 1; i < 10; i++) {
    const srv = SERVERS[i % 3];
    check(await openTerminalFor(srv.conn), `tab ${i + 1} on ${srv.name}`);
  }
  const tabs = await s.all("[role=tab][data-tab-key]");
  check(tabs.length === 10, `10 tabs open (${tabs.length})`);
  let allRight = true;
  const clickTab = (i) => s.exec("const t = document.querySelectorAll('[role=tab][data-tab-key]')[arguments[0]]; t.scrollIntoView({ inline: 'nearest' }); t.click();", [i]);
  for (let i = 0; i < tabs.length; i++) {
    await clickTab(i);
    await sleep(250);
    const label = await activeAttr("terminalLabel");
    const srv = SERVERS.find((x) => label.startsWith(`${x.name} (`));
    const head = await s.exec("return document.querySelector('[data-terminal-header]').textContent");
    await focusTerminal();
    await run(`clear; echo "host=$(cat /etc/sshm-test-name) tab=${i}"`);
    const ok = await waitScreen(new RegExp(`host=${srv.marker} tab=${i}`), 8000);
    if (!ok || !head.includes(srv.name)) {
      allRight = false;
      console.log(`    tab ${i}: label ${label}, header ${head}`);
    }
  }
  check(allRight, "every tab answers from the server its header names");
  const sessions = await s.invoke("sessions_list");
  check(sessions.length === 3, `the 10 tabs share 3 SSH connections (${sessions.length})`);
  await s.shot("p4-06-ten-tabs");

  console.log("10. Lock hides the terminals; unlock restores them");
  await clickTab(0);
  await focusTerminal();
  await run("echo before-lock-$((6*7))");
  await waitScreen(/before-lock-42/);
  await s.chord([K.ctrl, K.shift], "L");
  check(await s.hasText("Unlock", 10_000), "Ctrl+Shift+L locks from inside the terminal");
  const leftovers = await s.exec(`return document.querySelectorAll('.xterm').length + ':' + document.body.innerText.includes('before-lock-42');`);
  check(leftovers === "0:false", `no terminal content while locked (${leftovers})`);
  await s.shot("p4-07-locked");
  await s.type(await s.css("input[type=password]"), PASSWORD);
  await s.click(await s.button("Unlock"));
  await s.css("[data-terminal-key]", 20_000);
  const restored = await s.all("[role=tab][data-tab-key]");
  check(restored.length === 10, `10 tabs restored (${restored.length})`);
  await s.exec("location.hash = '#/terminal'");
  await clickTab(0);
  check(await waitScreen(/before-lock-42/, 10_000), "screen content restored from the buffer");
  await focusTerminal();
  await run("echo after-unlock-$((5*5))");
  check(await waitScreen(/after-unlock-25/), "the shell kept running and answers");

  console.log("11. Disconnection and manual reconnection");
  const first = sessions.find((x) => x.connectionId === SERVERS[0].conn.id);
  await s.invoke("session_close", { id: first.id });
  check(await s.hasText("Disconnected", 10_000), "tab shows Disconnected");
  check(/after-unlock-25/.test(await screen()), "content kept after the disconnection");
  await s.click(await s.button("Reconnect"));
  check(await waitAttr("terminalStatus", "running", 20_000), "Reconnect opens a new shell in the same tab");
  await focusTerminal();
  await run("echo again=$(cat /etc/sshm-test-name)");
  check(await waitScreen(/again=debian13/), "reconnected tab works");
  await s.shot("p4-08-reconnected");

  await s.end();
}

main()
  .catch(async (e) => {
    console.error(e);
    await s?.shot("p4-error").catch(() => undefined);
    process.exitCode = 1;
  })
  .finally(() => {
    const f = failures();
    console.log(f ? `\n${f} check(s) failed` : "\nAll checks passed");
    if (f) process.exitCode = 1;
    process.exit();
  });
