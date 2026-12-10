#!/bin/sh
# Installs bob's public key if mounted, optionally regenerates host keys
# (simulates a server whose identity changed), then runs sshd in foreground.
set -e
if ls /keys/*.pub >/dev/null 2>&1; then
  cat /keys/*.pub > /home/bob/.ssh/authorized_keys
  chown bob:bob /home/bob/.ssh/authorized_keys
  chmod 600 /home/bob/.ssh/authorized_keys
fi
if [ "${REGENERATE_HOST_KEYS:-0}" = 1 ]; then
  rm -f /etc/ssh/ssh_host_*
  ssh-keygen -A
fi
# Server name marker used by the terminal E2E tests.
if [ -n "${SSHM_TEST_NAME:-}" ]; then
  echo "$SSHM_TEST_NAME" > /etc/sshm-test-name
fi
# Port knocking (Phase 9 tests): drop new connections to 22 until knocked.
if [ "${SSHM_KNOCK:-0}" = 1 ]; then
  iptables -A INPUT -i lo -j ACCEPT
  iptables -A INPUT -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
  iptables -A INPUT -p tcp --dport 22 -j DROP
  iface=$(ip -o route show default 2>/dev/null | awk '{print $5; exit}')
  knockd -d -c /etc/sshm-knockd.conf -i "${iface:-eth0}"
fi
exec /usr/sbin/sshd -D -e
