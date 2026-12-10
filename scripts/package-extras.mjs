#!/usr/bin/env node
// Files the .deb needs besides what the Tauri bundler makes (PACKAGING §4),
// written to src-tauri/packaging/gen/ (not versioned):
//   copyright                 machine-readable (DEP-5), GPL-3+
//   THIRD-PARTY-LICENSES.gz   every bundled component with its licence texts
//   changelog.gz              Debian changelog from packaging/changelog.json
//   workshell.1.gz            manual page
//   tauri.deb.json            configuration overlay: extra files and Depends
//                             (libc6 version = the glibc of the build system)
// The user guides (docs/user/*.md) are copied into /usr/share/doc/workshell.
//
// Usage: node scripts/package-extras.mjs   (scripts/build-deb.sh runs it)

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

import { components } from "./gen-licenses.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const pkgDir = join(root, "src-tauri/packaging");
const out = join(pkgDir, "gen");
mkdirSync(out, { recursive: true });
const conf = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8"));
const version = conf.version;
// Project URL: taken from `repository` in Cargo.toml [workspace.package] once
// it is published (release checklist); until then nothing is invented.
const repository = /^repository\s*=\s*"([^"]+)"/m.exec(readFileSync(join(root, "Cargo.toml"), "utf8"))?.[1] ?? null;
const maintainer = conf.bundle.publisher; // the e-mail address is still a placeholder (pending@invalid)
// Reproducible gzip (no name, no time stamp), level 9 as Debian policy asks.
const gz = (text) => gzipSync(Buffer.from(text, "utf8"), { level: 9 });

// --- changelog ---------------------------------------------------------------
const entries = JSON.parse(readFileSync(join(pkgDir, "changelog.json"), "utf8"));
if (entries[0].version !== version) throw new Error(`changelog.json starts at ${entries[0].version}, tauri.conf.json says ${version}`);
const rfc2822 = (iso) => {
  const d = new Date(iso);
  const offset = iso.slice(-6).replace(":", "");
  const local = new Date(d.getTime() + (Number(offset.slice(0, 3)) * 60 + Math.sign(Number(offset.slice(0, 3)) || 1) * Number(offset.slice(3))) * 60_000);
  const day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][local.getUTCDay()];
  const month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][local.getUTCMonth()];
  const p = (n) => String(n).padStart(2, "0");
  return `${day}, ${p(local.getUTCDate())} ${month} ${local.getUTCFullYear()} ${p(local.getUTCHours())}:${p(local.getUTCMinutes())}:${p(local.getUTCSeconds())} ${offset}`;
};
const wrap = (text, width = 76, indent = "    ") => {
  const lines = [];
  let line = "";
  for (const word of text.split(/\s+/)) {
    if (line && (line + " " + word).length > width) {
      lines.push(line);
      line = indent + word;
    } else line = line ? `${line} ${word}` : word;
  }
  return [...lines, line].join("\n");
};
const changelog = entries
  .map((e) => `workshell (${e.version}) unstable; urgency=medium\n\n${e.changes.map((c) => "  " + wrap(`* ${c}`)).join("\n")}\n\n -- ${maintainer}  ${rfc2822(e.date)}\n`)
  .join("\n");
writeFileSync(join(out, "changelog.gz"), gz(changelog));

// --- manual page -------------------------------------------------------------
writeFileSync(join(out, "workshell.1.gz"), gz(readFileSync(join(pkgDir, "workshell.1"), "utf8")));

// --- third-party licences ----------------------------------------------------
const LICENCE_FILE = /^(licen[cs]e|copying|notice|unlicense|copyright|authors)([.-].*)?$/i;
function licenceFiles(dir, name) {
  const found = [];
  const walk = (d, depth) => {
    let items;
    try {
      items = readdirSync(d);
    } catch {
      return;
    }
    for (const f of items) {
      const p = join(d, f);
      let st;
      try {
        st = statSync(p);
      } catch {
        continue;
      }
      if (st.isFile() && LICENCE_FILE.test(f) && st.size < 400_000) found.push(p);
      // Crates that bundle C libraries keep their licences one or two levels down
      // (SQLCipher in sqlcipher-src, OpenSSL in openssl-src/openssl).
      else if (st.isDirectory() && depth > 0 && !/^(node_modules|target|tests?|src|examples|benches|\.git)$/.test(f)) walk(p, depth - 1);
    }
  };
  walk(dir, /-(src|sys)$/.test(name) ? 2 : 0);
  return found.sort();
}
const texts = new Map(); // text -> id
const blocks = [];
let missing = 0;
const section = (title, list) => {
  blocks.push(`${"=".repeat(78)}\n${title}\n${"=".repeat(78)}\n`);
  for (const c of list) {
    const files = licenceFiles(c.dir, c.name);
    const refs = files.map((f) => {
      const text = readFileSync(f, "utf8").replace(/\r\n/g, "\n").trim();
      if (!texts.has(text)) texts.set(text, `T${texts.size + 1}`);
      return `${relative(c.dir, f)}: see [${texts.get(text)}]`;
    });
    if (!files.length) missing++;
    blocks.push(`${c.name} ${c.version}\n  Licence: ${c.license}\n  Source: ${c.url}\n${refs.length ? refs.map((r) => "  " + r).join("\n") : "  (no licence file in the published package; licence as declared above)"}\n`);
  }
};
section("Rust crates compiled into /usr/bin/workshell", components.rust);
section("JavaScript packages bundled into the interface", components.npm);
const header = `Third-party components of WorkShell ${version}

WorkShell includes the components below. Each is distributed under its own
licence, declared next to its name; the full licence texts follow, each
printed once and referred to as [T1], [T2]...

SQLCipher (with SQLite) and OpenSSL are compiled in statically through the
crates sqlcipher-src and openssl-src; their licence texts are included with
those crates.

`;
const textBlock = [...texts.entries()].map(([text, id]) => `${"-".repeat(78)}\n[${id}]\n${"-".repeat(78)}\n${text}\n`).join("\n");
writeFileSync(join(out, "THIRD-PARTY-LICENSES.gz"), gz(header + blocks.join("\n") + "\n\nLICENCE TEXTS\n\n" + textBlock));

// --- copyright (DEP-5) -------------------------------------------------------
const licences = [...new Set([...components.rust, ...components.npm].map((c) => c.license))].sort();
const author = conf.bundle.copyright.replace(/^Copyright ©\s*/, ""); // "2026 Sergio Alfaro Lorite"
const copyright = `Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: WorkShell
Upstream-Contact: ${maintainer.includes("@invalid") ? `${author.replace(/^\d{4}\s+/, "")} (e-mail address to be published)` : maintainer}
${repository ? `Source: ${repository}\n` : ""}Comment: The program links in ${components.rust.length} Rust crates and bundles
 ${components.npm.length} JavaScript packages, each under its own licence, all compatible
 with GPL-3.0-or-later. Their list, versions, sources and full licence texts
 are in /usr/share/doc/workshell/THIRD-PARTY-LICENSES.gz. Licences in use:
 ${wrap(licences.join("; ") + ".", 76, " ")}

Files: *
Copyright: ${author}
License: GPL-3+

License: GPL-3+
 This program is free software: you can redistribute it and/or modify
 it under the terms of the GNU General Public License as published by
 the Free Software Foundation, either version 3 of the License, or
 (at your option) any later version.
 .
 This program is distributed in the hope that it will be useful,
 but WITHOUT ANY WARRANTY; without even the implied warranty of
 MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 GNU General Public License for more details.
 .
 You should have received a copy of the GNU General Public License
 along with this program.  If not, see <https://www.gnu.org/licenses/>.
 .
 On Debian systems, the complete text of the GNU General Public License
 version 3 can be found in "/usr/share/common-licenses/GPL-3".
`;
writeFileSync(join(out, "copyright"), copyright);

// --- AppStream metadata (software centres) -------------------------------------
// The homepage and contact e-mail are added once they are published; nothing
// is invented in the meantime.
const appId = conf.identifier;
const xml = (t) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const metainfo = `<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>${appId}</id>
  <metadata_license>CC0-1.0</metadata_license>
  <project_license>GPL-3.0-or-later</project_license>
  <name>WorkShell</name>
  <summary>Advanced SSH Server Management Platform</summary>
  <summary xml:lang="es">Plataforma avanzada de gestión de servidores SSH</summary>
  <developer id="${appId.split(".").slice(0, 2).join(".")}">
    <name>${xml(author.replace(/^\d{4}\s+/, ""))}</name>
  </developer>
  <description>
    <p>WorkShell keeps your SSH servers in one place. It opens real terminals on
    them, transfers files with SFTP or SCP, shows CPU, memory and disk usage
    without installing anything on the servers and runs commands and transfers
    on several servers at once.</p>
    <p>Everything it stores is encrypted with a master password. New host keys
    are always shown for confirmation and a changed host key stops the
    connection.</p>
    <p xml:lang="es">WorkShell reúne tus servidores SSH en un solo sitio. Abre terminales
    reales en ellos, transfiere archivos con SFTP o SCP, muestra el uso de
    procesador, memoria y disco sin instalar nada en los servidores y ejecuta
    comandos y transferencias en varios servidores a la vez.</p>
    <p xml:lang="es">Todo lo que guarda va cifrado con una contraseña maestra. Las claves de
    servidor nuevas siempre se muestran para confirmarlas y una clave cambiada
    detiene la conexión.</p>
  </description>
${repository ? `  <url type="homepage">${xml(repository)}</url>\n` : ""}  <launchable type="desktop-id">workshell.desktop</launchable>
  <provides>
    <binary>workshell</binary>
  </provides>
  <replaces>
    <id>com.sergioalfaro.sshmanager</id>
  </replaces>
  <categories>
    <category>Network</category>
    <category>RemoteAccess</category>
  </categories>
  <keywords>
    <keyword>ssh</keyword>
    <keyword>sftp</keyword>
    <keyword>scp</keyword>
    <keyword>terminal</keyword>
    <keyword>server</keyword>
  </keywords>
  <requires>
    <display_length compare="ge">1024</display_length>
  </requires>
  <supports>
    <control>pointing</control>
    <control>keyboard</control>
  </supports>
  <content_rating type="oars-1.1"/>
  <releases>
${entries.map((e) => `    <release version="${e.version}" date="${e.date.slice(0, 10)}"/>`).join("\n")}
  </releases>
</component>
`;
writeFileSync(join(out, `${appId}.metainfo.xml`), metainfo);

// --- user guides -------------------------------------------------------------
const guides = existsSync(join(root, "docs/user")) ? readdirSync(join(root, "docs/user")).filter((f) => f.endsWith(".md")) : [];
for (const g of guides) writeFileSync(join(out, `${g}.gz`), gz(readFileSync(join(root, "docs/user", g), "utf8")));

// --- configuration overlay ---------------------------------------------------
const glibc = /(\d+\.\d+)/.exec(execFileSync("ldd", ["--version"], { encoding: "utf8" }).split("\n")[0])?.[1];
if (!glibc) throw new Error("cannot read the glibc version");
const doc = "/usr/share/doc/workshell";
const files = {
  [`${doc}/copyright`]: "packaging/gen/copyright",
  [`${doc}/changelog.gz`]: "packaging/gen/changelog.gz",
  [`${doc}/THIRD-PARTY-LICENSES.gz`]: "packaging/gen/THIRD-PARTY-LICENSES.gz",
  "/usr/share/man/man1/workshell.1.gz": "packaging/gen/workshell.1.gz",
  [`/usr/share/metainfo/${appId}.metainfo.xml`]: `packaging/gen/${appId}.metainfo.xml`,
  ...Object.fromEntries(guides.map((g) => [`${doc}/${g}.gz`, `packaging/gen/${g}.gz`])),
};
const overlay = {
  // Debian's dh_strip would drop the compiler's .comment notes too (lintian
  // binary-has-unneeded-section); the Tauri bundler does not, so do it here.
  build: { beforeBundleCommand: "objcopy --remove-section=.comment target/release/workshell" },
  bundle: {
    linux: {
      deb: {
        // The bundler adds libwebkit2gtk-4.1-0 and libgtk-3-0. libc6: the glibc
        // the binary was linked against (Debian 12 in CI: 2.36, ADR-16).
        depends: [`libc6 (>= ${glibc})`, "libgcc-s1"],
        files,
      },
    },
  },
};
writeFileSync(join(out, "tauri.deb.json"), JSON.stringify(overlay, null, 2) + "\n");
console.log(`package extras for ${version}: libc6 >= ${glibc}, ${texts.size} licence texts, ${missing} components without a licence file, ${guides.length} guides`);
