#!/usr/bin/env node
// Lists the third-party components shipped in the application with their
// licences (RF-CFG-09): Rust crates linked into the binary (normal
// dependencies of workshell for x86_64 Linux) and the npm packages bundled
// into the interface (production dependencies). Writes
// src/generated/third-party.json; run it after changing dependencies
// (CI checks that it is up to date).
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const meta = JSON.parse(
  execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-unknown-linux-gnu"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 1 << 28,
  }),
);
const byId = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const start = meta.packages.find((p) => p.name === "workshell").id;
const seen = new Set();
const stack = [start];
while (stack.length) {
  const id = stack.pop();
  if (seen.has(id)) continue;
  seen.add(id);
  for (const d of nodes.get(id)?.deps ?? []) {
    if (d.dep_kinds.some((k) => k.kind === null)) stack.push(d.pkg);
    // Build dependencies that vendor C sources (openssl-src, sqlcipher-src)
    // end up compiled into the binary: list them, but not their own build tools.
    else if (d.dep_kinds.some((k) => k.kind === "build") && /-src$/.test(byId.get(d.pkg)?.name ?? "")) seen.add(d.pkg);
  }
}
const workspace = new Set(meta.workspace_members);
const rust = [...seen]
  .filter((id) => !workspace.has(id))
  .map((id) => byId.get(id))
  .map((p) => ({ name: p.name, version: p.version, license: p.license ?? (p.license_file ? "see licence file" : "unknown"), url: p.repository ?? p.homepage ?? `https://crates.io/crates/${p.name}`, dir: dirname(p.manifest_path) }))
  .sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));

const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8"));
const npm = Object.entries(lock.packages)
  .filter(([path, p]) => path.startsWith("node_modules/") && !p.dev && !p.optional)
  .map(([path, p]) => {
    const name = path.slice(path.lastIndexOf("node_modules/") + 13);
    let pkg = {};
    try {
      pkg = JSON.parse(readFileSync(join(root, path, "package.json"), "utf8"));
    } catch {
      /* not installed */
    }
    const repo = typeof pkg.repository === "string" ? pkg.repository : pkg.repository?.url;
    return { name, version: p.version, license: p.license ?? pkg.license ?? "unknown", url: pkg.homepage ?? repo?.replace(/^git\+/, "") ?? `https://www.npmjs.com/package/${name}`, dir: join(root, path) };
  })
  .sort((a, b) => a.name.localeCompare(b.name));

/** The components, with the folder holding each one's sources (for licence texts). */
export const components = { rust, npm };

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
const strip = (list) => list.map((c) => ({ name: c.name, version: c.version, license: c.license, url: c.url }));
const unknown = [...rust, ...npm].filter((c) => c.license === "unknown");
writeFileSync(join(root, "src/generated/third-party.json"), JSON.stringify({ rust: strip(rust), npm: strip(npm) }, null, 1) + "\n");
console.log(`${rust.length} crates, ${npm.length} npm packages${unknown.length ? `; unknown licence: ${unknown.map((u) => u.name).join(", ")}` : ""}`);
}
