#!/bin/sh
# Proportional memory (PSS, MiB) of WorkShell and its WebKit processes,
# per process and in total (RNF-12, RNF-13). Run it as root, or as the same
# user only for the WebKit processes: the application itself is not
# dumpable (hardening), so its own user cannot read its memory map.
# Usage: scripts/measure-memory.sh [user]     (default: the current user)
#        scripts/measure-memory.sh --follow <perf-log> [user]
#          waits for each "MEASURE <name>" line of e2e/perf.mjs (run with
#          SSHM_PERF_HOLD=10) and measures at that point.
set -eu
measure() {
  u="$1"
  for p in $(pgrep -u "$u" -f 'workshell|WebKitWebProcess|WebKitNetworkProcess' || true); do
    c=$(cat /proc/"$p"/comm 2>/dev/null || true)
    case "$c" in workshell | WebKitWebProces | WebKitNetworkPr) ;; *) continue ;; esac
    k=$(awk '/^Pss:/{print $2}' /proc/"$p"/smaps_rollup 2>/dev/null || echo 0)
    echo "$c ${k:-0}"
  done | awk '{t += $2; s[$1] += $2} END {for (n in s) printf "%s=%d ", n, s[n] / 1024; printf "total=%d MiB\n", t / 1024}'
}
if [ "${1:-}" = "--follow" ]; then
  log="$2"; u="${3:-$(id -un)}"; seen=""
  while :; do
    for n in $(grep '^MEASURE ' "$log" 2>/dev/null | cut -d' ' -f2); do
      case " $seen " in *" $n "*) ;; *) sleep 2; printf '%s: ' "$n"; measure "$u"; seen="$seen $n" ;; esac
    done
    grep -qE 'check\(s\) failed|All checks passed' "$log" 2>/dev/null && break
    sleep 1
  done
else
  measure "${1:-$(id -un)}"
fi
