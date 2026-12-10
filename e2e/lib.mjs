// Shared helpers for the end-to-end scripts: tauri-driver + plain W3C WebDriver.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export const PORT = 4444;
const BASE = `http://127.0.0.1:${PORT}`;
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export function setup({ app, shots, env }) {
  mkdirSync(shots, { recursive: true });
  const driver = spawn("tauri-driver", ["--port", String(PORT)], { env, stdio: "ignore" });
  process.on("exit", () => driver.kill());
  let failures = 0;
  const ok = (msg) => console.log(`  \u2714 ${msg}`);
  const fail = (msg) => {
    failures++;
    console.log(`  \u2718 ${msg}`);
  };
  const check = (cond, msg) => (cond ? ok(msg) : fail(msg));
  return { driver, ok, fail, check, failures: () => failures, APP: app, SHOTS: shots };
}

async function wd(method, path, body) {
  const res = await fetch(BASE + path, {
    method,
    headers: { "content-type": "application/json" },
    body: body ? JSON.stringify(body) : undefined,
  });
  const json = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(`${method} ${path}: ${JSON.stringify(json.value ?? json)}`);
  return json.value;
}


export async function waitDriver() {
  for (let i = 0; i < 50; i++) {
    try {
      await fetch(`${BASE}/status`);
      return;
    } catch {
      await sleep(200);
    }
  }
  throw new Error("tauri-driver did not start");
}

export class Session {
  static async start(app, shots) {
    const v = await wd("POST", "/session", {
      capabilities: { alwaysMatch: { "tauri:options": { application: app }, browserName: "wry" } },
    });
    const s = new Session(v.sessionId);
    s.shots = shots;
    return s;
  }
  constructor(id) {
    this.p = `/session/${id}`;
  }
  async find(using, value, timeout = 10_000) {
    const end = Date.now() + timeout;
    let last;
    while (Date.now() < end) {
      try {
        const v = await wd("POST", `${this.p}/element`, { using, value });
        return Object.values(v)[0];
      } catch (e) {
        last = e;
        await sleep(150);
      }
    }
    throw last;
  }
  css(sel, t) {
    return this.find("css selector", sel, t);
  }
  xpath(x, t) {
    return this.find("xpath", x, t);
  }
  button(text, t) {
    return this.xpath(`//button[normalize-space()='${text}']`, t);
  }
  async all(sel) {
    const v = await wd("POST", `${this.p}/elements`, { using: "css selector", value: sel });
    return v.map((e) => Object.values(e)[0]);
  }
  click(el) {
    return wd("POST", `${this.p}/element/${el}/click`, {});
  }
  type(el, text) {
    return wd("POST", `${this.p}/element/${el}/value`, { text });
  }
  text(el) {
    return wd("GET", `${this.p}/element/${el}/text`);
  }
  attr(el, name) {
    return wd("GET", `${this.p}/element/${el}/attribute/${name}`);
  }
  enabled(el) {
    return wd("GET", `${this.p}/element/${el}/enabled`);
  }
  exec(script, args = []) {
    return wd("POST", `${this.p}/execute/sync`, { script, args });
  }
  /** Runs `body` (async, may use `args`) and returns its result. */
  execAsync(body, args = []) {
    const script = `const done = arguments[arguments.length - 1]; const args = Array.from(arguments).slice(0, -1);
      (async () => { ${body} })().then((v) => done({ ok: v }), (e) => done({ err: String(e && (e.code || e.message) || e) }));`;
    return wd("POST", `${this.p}/execute/async`, { script, args }).then((r) => {
      if (r && "err" in r) throw new Error(r.err);
      return r?.ok;
    });
  }
  /** Invokes a backend command as the frontend does. */
  invoke(cmd, args = {}) {
    return this.execAsync("return await window.__TAURI_INTERNALS__.invoke(args[0], args[1]);", [cmd, args]);
  }
  keys(text) {
    return wd("POST", `${this.p}/actions`, {
      actions: [{ type: "key", id: "kbd", actions: [...text].flatMap((c) => [{ type: "keyDown", value: c }, { type: "keyUp", value: c }]) }],
    });
  }
  /** Presses a chord such as Ctrl+C: modifiers held while `key` is pressed. */
  chord(mods, key) {
    const down = mods.map((m) => ({ type: "keyDown", value: m }));
    const up = mods.map((m) => ({ type: "keyUp", value: m })).reverse();
    return wd("POST", `${this.p}/actions`, {
      actions: [{ type: "key", id: "kbd", actions: [...down, { type: "keyDown", value: key }, { type: "keyUp", value: key }, ...up] }],
    });
  }
  setWindowRect(rect) {
    return wd("POST", `${this.p}/window/rect`, rect);
  }
  async shot(name) {
    const b64 = await wd("GET", `${this.p}/screenshot`);
    writeFileSync(join(this.shots, `${name}.png`), Buffer.from(b64, "base64"));
  }
  async hasText(text, timeout = 10_000) {
    try {
      await this.xpath(`//*[contains(normalize-space(), "${text}")]`, timeout);
      return true;
    } catch {
      return false;
    }
  }
  end() {
    return wd("DELETE", this.p);
  }
}

