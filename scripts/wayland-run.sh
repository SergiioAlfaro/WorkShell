#!/bin/sh
# Usage: scripts/wayland-run.sh <command>   (needs weston and xwayland)
# Headless Weston (Wayland) with XWayland, like GNOME and KDE sessions: the app
# window is a Wayland client (GDK_BACKEND=wayland); X11 is there only for the
# clipboard fallback, as on those desktops.
set -eu
export XDG_RUNTIME_DIR=$(mktemp -d /tmp/wl-XXXXXX)
chmod 700 "$XDG_RUNTIME_DIR"
weston --backend=headless --renderer=pixman --xwayland --socket=wayland-sshm --width=1600 --height=1000 --idle-time=0 >"$XDG_RUNTIME_DIR/weston.log" 2>&1 &
W=$!
for i in $(seq 1 100); do
  d=$(sed -n 's/.*xserver listening on display \(:[0-9]*\).*/\1/p' "$XDG_RUNTIME_DIR/weston.log" | head -1)
  [ -S "$XDG_RUNTIME_DIR/wayland-sshm" ] && [ -n "$d" ] && break; sleep 0.1
done
export WAYLAND_DISPLAY=wayland-sshm GDK_BACKEND=wayland DISPLAY="$d"
set +e
"$@"
rc=$?
kill $W 2>/dev/null
exit $rc
