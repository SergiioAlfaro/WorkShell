#!/usr/bin/env node
// Checks WCAG 2.1 AA contrast for the colour tokens of both themes
// (src/styles/index.css). Text pairs need 4.5:1 (1.4.3); focus rings and
// form-control borders need 3:1 against their backgrounds (1.4.11).
//
// Usage: node scripts/check-contrast.mjs [--json out.json]   (exit 1 on failure)

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const css = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "../src/styles/index.css"), "utf8");

function block(selector) {
  const start = css.indexOf(`${selector} {`);
  if (start < 0) throw new Error(`no ${selector} block`);
  const body = css.slice(start, css.indexOf("}", start));
  return Object.fromEntries([...body.matchAll(/--c-([\w-]+):\s*(#[0-9a-f]{6})/gi)].map((m) => [m[1], m[2].toLowerCase()]));
}

const luminance = (hex) => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
export const ratio = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

/** `fg` painted at `alpha` over `bg` (Tailwind's bg-warning/10 and the like). */
const mix = (fg, bg, alpha) =>
  "#" + [1, 3, 5].map((i) => Math.round(parseInt(fg.slice(i, i + 2), 16) * alpha + parseInt(bg.slice(i, i + 2), 16) * (1 - alpha)).toString(16).padStart(2, "0")).join("");

// Status text drawn on a tint of its own colour (alerts, badges).
const TINTS = [["warning", 0.1], ["danger", 0.15], ["info", 0.1], ["success", 0.1]];

const BACKGROUNDS = ["bg", "surface", "surface-raised"];
const TEXT = ["text", "text-muted", "primary", "primary-strong", "info", "success", "warning", "danger"];
const PAIRS = [
  ...TEXT.flatMap((fg) => BACKGROUNDS.map((bg) => [fg, bg, 4.5])),
  ["text", "primary-subtle", 4.5],
  ["primary", "primary-subtle", 4.5],
  ["primary-strong", "primary-subtle", 4.5],
  ["text-muted", "primary-subtle", 4.5],
  ["on-primary", "primary", 4.5],
  ["on-primary", "primary-strong", 4.5],
  ["text", "term-bg", 4.5],
  ...["bg", "surface", "surface-raised", "primary-subtle"].map((bg) => ["focus", bg, 3]),
  ...BACKGROUNDS.map((bg) => ["control-border", bg, 3]),
];

let failed = 0;
const PAIRS_T = [];
const report = {};
for (const theme of [":root", '[data-theme="dark"]']) {
  const light = block(":root");
  const tokens = theme === ":root" ? light : { ...light, ...block(theme) };
  const name = theme === ":root" ? "light" : "dark";
  report[name] = [];
  console.log(`\n${name}`);
  for (const [c, a] of TINTS) for (const base of ["bg", "surface"]) {
    tokens[`${c}-tint-${base}`] = mix(tokens[c], tokens[base], a);
    PAIRS_T.push([c, `${c}-tint-${base}`, 4.5], ["text", `${c}-tint-${base}`, 4.5]);
  }
  for (const [fg, bg, min] of [...PAIRS, ...PAIRS_T.splice(0)]) {
    if (!tokens[fg] || !tokens[bg]) {
      console.log(`  ✘ missing token ${tokens[fg] ? bg : fg}`);
      failed++;
      continue;
    }
    const r = ratio(tokens[fg], tokens[bg]);
    const pass = r >= min;
    if (!pass) failed++;
    report[name].push({ fg, bg, ratio: Math.round(r * 100) / 100, min, pass });
    console.log(`  ${pass ? "✔" : "✘"} ${fg.padEnd(15)} on ${bg.padEnd(15)} ${r.toFixed(2)}:1 (≥ ${min})`);
  }
}
const out = process.argv.indexOf("--json");
if (out > 0) writeFileSync(process.argv[out + 1], JSON.stringify(report, null, 2));
console.log(failed ? `\n${failed} pair(s) below AA` : "\nAll pairs meet WCAG 2.1 AA");
process.exit(failed ? 1 : 0);
