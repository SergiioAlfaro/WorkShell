#!/bin/sh
# Installs the .deb in a clean system, starts the app as an unprivileged
# user under Xvfb, then removes the package and checks that it left no
# package files behind while keeping the user's data (PACKAGING.md §9).
# Usage (as root, inside a clean container or VM): sh install-test.sh ./workshell_X_amd64.deb
set -eu
DEB="$1"
export DEBIAN_FRONTEND=noninteractive

step() { printf '\n== %s\n' "$*"; }
die() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

step "Install package and test tools"
apt-get update -q
apt-get install -y -q "$DEB" xvfb xauth dbus-x11 >/dev/null
command -v workshell >/dev/null || die "workshell not on PATH"
test -f /usr/share/applications/workshell.desktop || die ".desktop missing"
test -f /usr/share/icons/hicolor/128x128/apps/workshell.png || die "icon missing"
FILES=$(dpkg -L workshell | while read -r f; do [ -f "$f" ] && echo "$f"; done)

step "Root is refused"
if workshell >/dev/null 2>&1; then die "app accepted running as root"; fi

step "Start as an unprivileged user (10 s)"
id tester >/dev/null 2>&1 || useradd -m tester
set +e
su tester -c 'timeout 10 xvfb-run -a dbus-launch --exit-with-session workshell' >/tmp/app.out 2>&1
RC=$?
set -e
[ "$RC" -eq 124 ] || { cat /tmp/app.out; die "app exited early with code $RC"; }
DATA=/home/tester/.local/share/workshell
LOGS=/home/tester/.local/state/workshell/logs
test -d "$DATA" || die "data directory not created"
[ "$(stat -c %a "$DATA")" = 700 ] || die "data directory is not 0700"
ls "$LOGS"/workshell.*log >/dev/null 2>&1 || die "no log file"
grep -q "starting WorkShell" "$LOGS"/workshell.*log || die "log has no start line"
for f in "$LOGS"/*; do [ "$(stat -c %a "$f")" = 600 ] || die "$f is not 0600"; done

step "Remove package"
apt-get remove -y -q workshell >/dev/null
for f in $FILES; do [ ! -e "$f" ] || die "left behind: $f"; done
test -d "$DATA" || die "user data was deleted on remove"
echo "\nOK: install, start, permissions and removal checks passed"
