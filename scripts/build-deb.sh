#!/bin/sh
# Builds the .deb with the extra files Debian expects (copyright, changelog,
# manual page, third-party licences, user guides) and checks it with lintian.
# Usage: scripts/build-deb.sh            (CI runs it in Debian 12, ADR-16)
set -eu
cd "$(dirname "$0")/.."
node scripts/package-extras.mjs
npx tauri build --bundles deb --config src-tauri/packaging/gen/tauri.deb.json
version=$(node -p 'require("./src-tauri/tauri.conf.json").version')
deb="target/release/bundle/deb/workshell_${version}_amd64.deb"
if command -v lintian >/dev/null; then
  # Profile-independent: errors fail the build; the remaining warnings are
  # justified in docs/fase1/PACKAGING.md §9. The bogus-mail-host tags stay
  # until the maintainer's address is known (Q-07).
  lintian --suppress-tags bogus-mail-host,bogus-mail-host-in-debian-changelog "$deb" | tee target/lintian.txt
  if grep -q '^E:' target/lintian.txt; then echo "lintian errors" >&2; exit 1; fi
fi
if command -v desktop-file-validate >/dev/null; then
  tmp=$(mktemp -d)
  dpkg-deb -x "$deb" "$tmp"
  desktop-file-validate "$tmp/usr/share/applications/workshell.desktop"
  rm -r -- "$tmp"
fi
echo "$deb"
