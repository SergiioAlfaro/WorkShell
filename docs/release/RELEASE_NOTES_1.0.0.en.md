# WorkShell 1.0.0 — Release notes

> **DRAFT** — not published. To be finalised when the release checklist is complete (`CHECKLIST_1.0.0.md`).

WorkShell is a desktop application for Debian and Ubuntu that keeps your SSH servers in one place, opens real terminals, transfers files and monitors servers, with everything it stores encrypted under a master password. This is its first public release.

## Highlights

- **Connections:** groups, favourites and sensitive (production) groups. Import from `~/.ssh/config`, step-by-step connection test, jump hosts (ProxyJump).
- **Authentication:** SSH agent, private keys (Ed25519, ECDSA, RSA; OpenSSH or PEM), password and keyboard-interactive (two-factor). Secrets are saved only if you ask, always encrypted.
- **Server identity:**
  - unknown host keys are always confirmed with their fingerprint;
  - changed keys stop the connection;
  - the system and user `known_hosts` are read, including hashed hosts and `@revoked`.
- **Terminal:**
  - real PTY with tabs, search, safe multi-line paste, link confirmation and reconnect;
  - font, size, cursor, colours and scrollback can be changed.
- **File transfer:**
  - two-panel browser with SFTP, and SCP for servers without SFTP;
  - persistent queue with parallel transfers, automatic retries and resume;
  - conflict handling that never overwrites without asking.
- **Remote monitor:** CPU, memory, disks, uptime and load, without installing anything on the server.
- **History:** searchable history of connections, transfers and security events, with CSV/JSON export. Command history is optional and encrypted.
- **Dashboard and settings:**
  - a Dashboard you can customise;
  - desktop notifications;
  - encrypted backup and an export of your connections without secrets.
- **Accessibility and languages:**
  - the interface in eight languages: English, Spanish, Catalan, Galician, Basque, French, Italian and Portuguese;
  - WCAG 2.1 AA checked automatically, with full keyboard use.

## Security

- **Encryption:** the master password is never stored. It goes through Argon2id (≈1 s, 128 MiB). The database is encrypted with SQLCipher and each saved secret again with XChaCha20-Poly1305.
- **Hardening:**
  - keys live in locked memory and are wiped when the application locks;
  - the process cannot be read by other programs of the same user;
  - files are only readable by you;
  - the application refuses to run as root.
- **No telemetry:** no data leaves your computer except the connections you open.
- **Before release:** a security review against the project's threat model found no high-severity issues. Its two medium findings are fixed: notifications no longer show file names, and the application now asks before retrying after three failed logins.

## Installation

```sh
sudo apt install ./workshell_1.0.0_amd64.deb
```

Supported: Debian 12 and 13, Ubuntu 24.04 and 26.04 (amd64); GNOME, KDE Plasma, Xfce; Wayland and X11. See the user guide in `/usr/share/doc/workshell/`.

## Known limitations

- Rotating the internal data key is planned for 1.x. Changing the master password works and keeps every credential.
- On a Wayland session without XWayland and without the data-control protocol, terminal copy/paste is unavailable.
- PuTTY `.ppk` keys must be converted to OpenSSH format first.
- The remote monitor supports Linux servers only.

## Licence

GPL-3.0-or-later. Copyright © 2026 Sergio Alfaro Lorite. Third-party licences: `/usr/share/doc/workshell/THIRD-PARTY-LICENSES.gz`.
