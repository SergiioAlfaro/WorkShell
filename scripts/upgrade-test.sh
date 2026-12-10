#!/bin/sh
# Upgrade, removal and purge keep the user's data (ROADMAP F8, PACKAGING §9).
# OLD may be an SSH Manager package (ssh-manager_*.deb, up to 0.10.0) and NEW
# a WorkShell one: then the rename is checked too (ADR-50).
#   1. install OLD, create a vault, a group, a connection with a saved password,
#      preferences, settings and (0.10.0+) a port-knocking configuration;
#   2. upgrade to NEW: the vault opens, everything is there, the saved password
#      works; after a rename the old package is gone, there is one menu entry
#      and the folders were moved (old names left as links, nothing copied);
#   3. remove NEW: package files gone, the user's data untouched;
#   4. reinstall NEW: the same data opens again;
#   5. purge: the user's data is still untouched (it lives in the user's home).
# Usage (as root, with tauri-driver and Node, test SSH servers up):
#   scripts/upgrade-test.sh OLD.deb NEW.deb
set -eu
OLD=$(readlink -f "$1")
NEW=$(readlink -f "$2")
ROOT=$(cd "$(dirname "$0")/.." && pwd)
U=sshm-upgrade
export DEBIAN_FRONTEND=noninteractive

step() { printf '\n== %s\n' "$*"; }
die() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
pkg() { dpkg-deb -f "$1" Package; }
OLD_PKG=$(pkg "$OLD")
NEW_PKG=$(pkg "$NEW")
OLD_BIN=/usr/bin/$OLD_PKG
NEW_BIN=/usr/bin/$NEW_PKG
as_user() { su "$U" -c "cd '$ROOT' && SSHM_E2E_SHOTS=/tmp/$U-shots xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/upgrade.mjs $1 $2"; }
version() { dpkg-query -W -f '${Version}' "$1" 2>/dev/null || true; }
installed() { dpkg-query -W -f '${Status}' "$1" 2>/dev/null | grep -q 'install ok installed'; }
db_of() { if [ "$1" = ssh-manager ]; then echo ssh-manager.db; else echo workshell.db; fi; }

# A fresh user each run, so that its home holds only what this test creates.
if id "$U" >/dev/null 2>&1; then pkill -u "$U" 2>/dev/null || true; sleep 1; userdel -r "$U" 2>/dev/null || true; fi
useradd -m "$U"
H=/home/$U
OLD_DATA=$H/.local/share/$OLD_PKG
DATA=$H/.local/share/$NEW_PKG
DB=$(db_of "$NEW_PKG")

step "Install $(basename "$OLD")"
apt-get install -y -q --allow-downgrades "$OLD" >/dev/null
OLD_V=$(version "$OLD_PKG")
as_user seed "$OLD_BIN" || die "seeding data with $OLD_PKG $OLD_V failed"
test -f "$OLD_DATA/$(db_of "$OLD_PKG")" && test -f "$OLD_DATA/vault.json" || die "no data after seeding"
for f in "$OLD_DATA"/*; do [ "$(stat -c %a "$f")" = 600 ] || die "$f is not 0600"; done
SUM_BEFORE=$(sha256sum "$OLD_DATA/vault.json" | cut -d' ' -f1)
FILES_BEFORE=$(find "$OLD_DATA" -type f | wc -l)

step "Upgrade to $(basename "$NEW")"
apt-get install -y -q "$NEW" >/dev/null
NEW_V=$(version "$NEW_PKG")
[ "$NEW_PKG$NEW_V" != "$OLD_PKG$OLD_V" ] || die "version did not change ($NEW_V)"
echo "  $OLD_PKG $OLD_V -> $NEW_PKG $NEW_V"
if [ "$OLD_PKG" != "$NEW_PKG" ]; then
  installed "$OLD_PKG" && die "$OLD_PKG still installed next to $NEW_PKG"
  [ ! -e "/usr/share/applications/$OLD_PKG.desktop" ] || die "old menu entry left behind"
  [ ! -e "$OLD_BIN" ] || die "old binary left behind"
  test -f "/usr/share/applications/$NEW_PKG.desktop" || die "new menu entry missing"
  echo "  $OLD_PKG removed by Conflicts/Replaces; one menu entry"
  # The data is still in the old folder until the first start.
  test -f "$OLD_DATA/vault.json" || die "the upgrade touched the user's data"
fi
as_user verify "$NEW_BIN" || die "data not usable after upgrading"
if [ "$OLD_PKG" != "$NEW_PKG" ]; then
  [ -L "$OLD_DATA" ] || die "$OLD_DATA is not a link to the new folder"
  [ "$(readlink "$OLD_DATA")" = "$NEW_PKG" ] || die "link points to $(readlink "$OLD_DATA")"
  for d in "$H/.local/state" "$H/.cache"; do
    [ ! -d "$d/$OLD_PKG" ] || [ -L "$d/$OLD_PKG" ] || die "$d/$OLD_PKG not migrated"
  done
  test -f "$DATA/$DB" || die "no $DB after the migration"
  [ ! -e "$DATA/$(db_of "$OLD_PKG")" ] || die "old database file still there (duplicate?)"
  [ "$(find "$H/.local/share" -name '*.db' -type f | wc -l)" = 1 ] || die "more than one database"
  [ "$(stat -c %a "$DATA")" = 700 ] || die "migrated folder is not 0700"
  echo "  folders moved, links left, database renamed; $FILES_BEFORE files before"
fi
[ "$(sha256sum "$DATA/vault.json" | cut -d' ' -f1)" = "$SUM_BEFORE" ] || die "vault.json changed on upgrade"

step "Remove"
FILES=$(dpkg -L "$NEW_PKG" | while read -r f; do [ -f "$f" ] && echo "$f"; done)
apt-get remove -y -q "$NEW_PKG" >/dev/null
for f in $FILES; do [ ! -e "$f" ] || die "left behind: $f"; done
test -f "$DATA/$DB" && test -f "$DATA/vault.json" || die "removal deleted the user's data"
[ "$(stat -c %a "$DATA")" = 700 ] || die "data folder permissions changed"

step "Reinstall"
apt-get install -y -q "$NEW" >/dev/null
as_user verify "$NEW_BIN" || die "data not usable after reinstalling"

step "Purge"
apt-get purge -y -q "$NEW_PKG" >/dev/null
installed "$NEW_PKG" && die "still installed"
test -f "$DATA/$DB" && test -f "$DATA/vault.json" || die "purge deleted the user's data"

pkill -u "$U" 2>/dev/null || true; sleep 1; userdel -r "$U" 2>/dev/null || true
echo "OK: upgrade $OLD_PKG $OLD_V -> $NEW_PKG $NEW_V, removal, reinstall and purge keep the user's data"
