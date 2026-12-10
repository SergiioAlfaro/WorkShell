#!/bin/sh
# Manages the local OpenSSH test servers (Docker or Podman with compose).
# up: generates a throw-away client key for "bob" and starts the servers.
# rotate <service>: regenerates a server's host keys (host key changed test).
set -eu
cd "$(dirname "$0")/../test/ssh-servers"
COMPOSE="${COMPOSE:-docker compose}"
case "${1:-}" in
  up)
    mkdir -p .keys
    [ -f .keys/bob ] || ssh-keygen -q -t ed25519 -N '' -C bob@sshm-test -f .keys/bob
    # RSA key protected by a passphrase (passphrase-protected key tests).
    [ -f .keys/bob_rsa ] || ssh-keygen -q -t rsa -b 3072 -N 'bob-rsa-passphrase' -C bob-rsa@sshm-test -f .keys/bob_rsa
    $COMPOSE up -d --build
    ;;
  down) $COMPOSE down -v ;;
  ps) $COMPOSE ps ;;
  rotate)
    $COMPOSE stop "$2"
    $COMPOSE run -d --service-ports -e REGENERATE_HOST_KEYS=1 --name "sshm-test-$2-rotated" "$2"
    ;;
  *) echo "usage: $0 up|down|rotate <service>" >&2; exit 2 ;;
esac
