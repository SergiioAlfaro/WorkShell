#!/bin/sh
# Prepares the monitor-lab test server for e2e/monitor_history.mjs (removes
# `df` so a metric is unavailable) and restores it; also counts the `exec`
# requests the servers logged in the windows where sampling must be paused.
# Usage: scripts/e2e-monitor-prepare.sh break|restore|count <pause-windows.json>
set -eu
LAB=sshm-test-monitor-lab-1
case "${1:-}" in
  break) docker exec "$LAB" sh -c '[ -e /usr/bin/df.off ] || mv /usr/bin/df /usr/bin/df.off' ;;
  restore) docker exec "$LAB" sh -c '[ -e /usr/bin/df.off ] && mv /usr/bin/df.off /usr/bin/df; true' ;;
  count)
    node -e '
      const w = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
      const { execFileSync } = require("child_process");
      let bad = 0;
      for (const c of ["sshm-test-ubuntu2404-1", "sshm-test-busybox-1", "sshm-test-monitor-lab-1"]) {
        const log = execFileSync("sh", ["-c", `docker logs --timestamps ${c} 2>&1`], { encoding: "utf8", maxBuffer: 1 << 28 });
        const times = log.split("\n").filter((l) => l.includes("request exec")).map((l) => Date.parse(l.slice(0, 30)));
        for (const x of w) {
          const n = times.filter((t) => t >= x.from && t <= x.to).length;
          const before = times.filter((t) => t >= x.from - 10000 && t < x.from - 1500).length;
          console.log(`${c}: ${x.what}: ${n} exec requests in ${((x.to - x.from) / 1000).toFixed(1)} s (${before} in the 8.5 s before)`);
          bad += n;
        }
      }
      process.exit(bad ? 1 : 0);
    ' "$2" ;;
  *) echo "usage: $0 break|restore|count <pause-windows.json>" >&2; exit 2 ;;
esac
