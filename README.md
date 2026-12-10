<p align="center">
  <img src="assets/icon.svg" alt="WorkShell logo" width="112">
</p>

<h1 align="center">WorkShell</h1>

<p align="center"><strong>Advanced SSH Server Management Platform for Linux</strong></p>

<p align="center">
  Secure connections · real terminals · SFTP/SCP transfers · agentless monitoring · port knocking · bulk operations
</p>

---

## Introduction

WorkShell is a desktop application for Debian and Ubuntu that keeps your SSH servers in one place. From one window you can open real terminals, move files with SFTP or SCP, watch CPU, memory and disks without installing anything on the servers, and run a command or a transfer on many servers at once with a separate result for each one.

Everything WorkShell stores on your computer (servers, saved passwords, history, settings) is encrypted with a master password that only you know. Host keys are always verified, and WorkShell never changes your `~/.ssh` configuration or your private keys.

WorkShell is built with Tauri 2 (Rust backend, React + TypeScript interface) and is free software under the GPL-3.0-or-later licence.

> **Project status:** version **0.11.0**, under active development. No official release has been published yet; binaries will be provided later through GitHub Releases. Up to version 0.10.0 the project was called **SSH Manager**. WorkShell takes over its data automatically ([migration guide](docs/fase10/MIGRACION_WORKSHELL.md), in Spanish).

## Main features

- **Connection manager:** servers organised in groups, with colours, favourites and search. Groups can be marked as *sensitive* (production), which asks for stronger confirmations. Servers can be imported from `~/.ssh/config` without modifying it.
- **Authentication:** SSH agent, private keys, password and keyboard-interactive, in the order you choose. Passwords and passphrases are only saved if you ask, and always encrypted. ProxyJump (jump hosts) is supported.
- **Host-key verification:** new keys are shown for confirmation and a changed key blocks the connection. Accepted keys go to WorkShell's own `known_hosts` file and, optionally, also to `~/.ssh/known_hosts`.
- **SSH terminal:** real terminal (xterm.js) with tabs, search, safe paste, reconnection and an optional encrypted command history.
- **File transfer:** two-panel explorer with SFTP or SCP, a persistent queue, configurable parallelism, conflict handling, automatic retries and resume after a restart.
- **Remote monitor:** CPU, memory, swap, disks, uptime and load of Linux servers, without agents.
- **Port knocking:** an optional per-server knock sequence (TCP/UDP) sent before connecting.
- **Bulk operations:** one command, upload or download on many servers at once, with per-server results.
- **History:** searchable activity log with filters and CSV/JSON export, without secrets.
- **Interface:** light and dark purple themes, collapsible sidebar, keyboard shortcuts, eight languages (English, Spanish, Catalan, Galician, Basque, French, Italian, Portuguese) and WCAG 2.1 AA accessibility checks.

## Screenshots

Real screenshots taken by the end-to-end tests against local OpenSSH test servers, with the interface in Spanish. Every screen is also available in English and the other languages.

| Unlock screen | Bulk command: per-server results |
|---|---|
| ![WorkShell unlock screen](docs/images/screens/ws-01-unlock.png) | ![Bulk command results](docs/images/screens/p9-09-bulk-results.png) |
| **Port knocking configuration** | **Bulk upload results** |
| ![Port knocking tab](docs/images/screens/p9-02-knocking-test.png) | ![Bulk upload results](docs/images/screens/p9-13-bulk-upload-results.png) |

## Technologies

| Layer | Technology |
|---|---|
| Desktop shell | [Tauri 2](https://tauri.app) on WebKitGTK 4.1 |
| Backend | Rust (edition 2024, ≥ 1.94), Tokio, [russh](https://github.com/Eugeny/russh) (SSH, SFTP), own SCP client |
| Storage and crypto | SQLite with SQLCipher (whole-database encryption), Argon2id, HKDF, XChaCha20-Poly1305 |
| Frontend | React, TypeScript, Vite, Tailwind CSS, Radix UI, Lucide icons, xterm.js, i18next, zustand |
| IPC contract | TypeScript bindings generated from Rust types with ts-rs |
| Tests | cargo test, Vitest, WebDriver end-to-end tests (tauri-driver), axe-core, cargo-fuzz |
| Packaging | Debian package (`.deb`) checked with lintian |

## Architecture

WorkShell is a single Tauri process. The Rust backend owns all network, disk and secret access. The React interface only displays data and calls explicitly allowed IPC commands, and every protected command is refused while the application is locked.

```
React + TypeScript UI (WebView)
        │  IPC commands (per-command permissions) + events
        ▼
Rust backend (AppState: sessions, transfers, bulk, monitor, history)
  ├─ sshm-ssh       SSH client, host keys, authentication, port knocking
  ├─ sshm-transfer  SFTP/SCP engine and transfer queue
  ├─ sshm-monitor   agentless remote monitor
  ├─ sshm-vault     master password, key derivation, encryption
  ├─ sshm-storage   SQLCipher database and migrations
  └─ sshm-core      shared types, errors, XDG paths, data migration
```

The `sshm-` prefix of the internal crates is the project's historical internal name, kept on purpose. Design documents are in Spanish: [architecture](docs/fase1/ARCHITECTURE.md), [technical decisions (ADRs)](docs/fase1/TECHNICAL_DECISIONS.md), [database](docs/fase1/DATABASE_DESIGN.md), [security](docs/fase1/SECURITY.md).

## System requirements

- Linux x86_64. Debian 12/13 or Ubuntu 24.04/26.04 are the targets. Testing so far has been done on Ubuntu 24.04 (X11 and Wayland); see [external validation](docs/VALIDACION_EXTERNA.md) for what is still pending.
- WebKitGTK 4.1 and GTK 3 (installed automatically by the package).
- A normal user account: WorkShell refuses to run as root.
- Servers: any SSH server. The monitor works with Linux servers. SFTP or `scp` is needed for transfers.

## Installation on Debian and Ubuntu

No official binaries have been published yet. Until the first GitHub Release, build the package from source (next section).

### Installing the `.deb` package

```sh
sudo apt install ./workshell_<version>_amd64.deb
```

`apt` installs the required libraries. Start **WorkShell** from the applications menu or run `workshell`.

- **Remove:** `sudo apt remove workshell` (or `purge`). Your data is kept in `~/.local/share/workshell`.
- **Coming from SSH Manager:** the `workshell` package replaces `ssh-manager`, and your data is migrated at the first start. Nothing is copied or deleted.

## Building from source

On Debian 12+ or Ubuntu 22.04+:

```sh
sudo apt install libwebkit2gtk-4.1-dev build-essential pkg-config librsvg2-dev libssl-dev perl \
                 lintian desktop-file-utils
# Rust ≥ 1.94 (https://rustup.rs) and Node.js 22
git clone https://github.com/SergiioAlfaro/WorkShell.git
cd WorkShell
npm ci
npx tauri build --no-bundle     # binary: target/release/workshell
scripts/build-deb.sh            # package: target/release/bundle/deb/workshell_<version>_amd64.deb
```

`scripts/build-deb.sh` adds the copyright file, changelog, manual page, third-party licences and user guides, then checks the package with lintian. More development tasks are listed under [Development](#development).

## Initial setup

1. Choose the language.
2. Create the master password. It is never stored and **cannot be recovered**: without it the stored data cannot be opened.
3. Create your first connection (**Connections → New connection**), or import entries from `~/.ssh/config`.
4. Use **Test** to check name resolution, the server identity, authentication and SFTP/SCP availability.

The application locks itself after a period of inactivity (10 minutes by default) and with Ctrl+L.

## Security

- The whole database is encrypted with SQLCipher. Secrets are encrypted with XChaCha20-Poly1305, using keys derived from the master password with Argon2id. Files are created with permissions 0600 and folders with 0700.
- No secrets go to logs, the activity history, exports or desktop notifications. Automated tests look for marked secrets on disk.
- Host keys are verified strictly, and unknown or changed keys are never accepted silently.
- Repeated failed logins ask for confirmation, to avoid fail2ban lockouts.
- The interface runs under a strict CSP and has per-command IPC permissions.
- The application refuses to run as root and never modifies `~/.ssh/config` or your private keys.

Details: [security design](docs/fase1/SECURITY.md) and [security review](docs/fase8/REVISION_SEGURIDAD.md) (Spanish).

## Port knocking

Some servers keep SSH closed until they receive a secret sequence of connection attempts on other ports. For each connection you can define:

- 1 to 16 knocks, each TCP or UDP;
- the pause between knocks;
- how long to wait for the SSH port;
- retries of the whole sequence.

When connecting, WorkShell sends the sequence from your computer, waits for the SSH port to open and hands that same socket to SSH. If the port stays closed, the connection fails with a clear error and no SSH attempt is made. A manual test checks whether the port opens, without logging in.

WorkShell never changes the server's firewall, and the sequence never appears in logs, history or exports. Port knocking cannot be combined with a jump host on the same connection. See [user guide §9](docs/user/user-guide.en.md#9-port-knocking).

## Bulk operations

The **Bulk operations** section (Ctrl+7) works on several servers at once. You choose servers by group, one by one or both, with exclusions; selecting runs nothing.

- **Commands:** each server runs the command independently, with limited concurrency (1–16) and a time limit per server. You get stdout, stderr, the exit code and the duration of each server, and you can cancel or retry only the failed servers.
- **Uploads:** a common destination or a different one per server, SFTP or SCP, and a fixed policy for existing files (skip, overwrite or rename).
- **Downloads:** files from many servers, each into its own local folder.

A confirmation shows the exact command and the list of servers. Destructive or privileged commands, sensitive groups and root connections require typing the number of servers. A server only counts as completed with exit code 0, and there is never a global «success». See [user guide §10](docs/user/user-guide.en.md#10-bulk-operations).

## SFTP and SCP transfers

The two-panel explorer copies files and folders in both directions, creates, renames and deletes, and shows progress, speed and time left. The queue survives restarts, retries after lost connections and asks what to do on name conflicts. SCP is used when the connection asks for it or when the server has no SFTP. See [user guide §7](docs/user/user-guide.en.md#7-file-transfer-sftp-and-scp).

## SSH terminal

The terminal is real (xterm.js), so full-screen programs such as `vim`, `htop` and `mc` work. It has tabs per session, safe multi-line paste, search, links that open only after confirmation, reconnection and configurable appearance. The command history is optional, approximate and encrypted, and is off by default. See [user guide §6](docs/user/user-guide.en.md#6-terminal).

## Remote monitoring

The remote monitor shows CPU, memory, swap, disks, uptime and load of connected Linux servers, refreshed every 5 seconds by default (2–60 s). It only reads `/proc` and standard commands, installs nothing, and explains any value it cannot read. See [user guide §8](docs/user/user-guide.en.md#8-remote-monitor).

## Additional documentation

| Document | Language |
|---|---|
| [User guide](docs/user/user-guide.en.md) | English |
| [Guía de usuario](docs/user/guia-usuario.es.md) | Spanish |
| [Complete manual (PDF)](docs/WorkShell_Documentation_ES.pdf) · [Markdown source](docs/WorkShell_Documentation_ES.md) | Spanish |
| [Migration from SSH Manager](docs/fase10/MIGRACION_WORKSHELL.md) | Spanish |
| [Design documents](docs/fase1/README.md): requirements, architecture, security, packaging, testing strategy, ADRs | Spanish |
| Phase reports: [`docs/fase2`](docs/fase2/INFORME_FASE2.md) … [`docs/fase10`](docs/fase10/INFORME_WORKSHELL.md) | Spanish |
| [Changelog](CHANGELOG.md) | English |

## Development

### Repository layout

| Path | Contents |
|------|----------|
| `crates/sshm-core` | Shared domain types: errors, activity events, ids, XDG paths, private atomic file writes |
| `crates/sshm-vault` | Master password: Argon2id, HKDF, XChaCha20-Poly1305, password policy, throttling |
| `crates/sshm-storage` | SQLCipher database, migrations, storage thread, repositories |
| `crates/sshm-ssh` | russh client, host verification, authentication, ProxyJump, known_hosts, `~/.ssh/config` import |
| `src-tauri` | Tauri 2 application: commands, lock guard, inactivity watcher, logging, hardening |
| `src` | React + TypeScript frontend (features, shared UI, i18n, generated IPC bindings) |
| `e2e` | End-to-end smoke test through the real window (tauri-driver) |
| `test/ssh-servers` | OpenSSH test servers (Docker/Podman compose) for Phase 3+ |
| `scripts` | Packaging (`build-deb.sh`, `package-extras.mjs`), install/upgrade tests, test-server helper, PDF generator (`scripts/docs`) |
| `crates/sshm-transfer`, `crates/sshm-monitor` | SFTP/SCP engine and transfer queue; agentless remote monitor (with fuzz targets) |
| `docs` | User guides, design documents, phase reports, Spanish PDF manual |

### Build requirements

Debian 12+/Ubuntu 22.04+ with `libwebkit2gtk-4.1-dev build-essential pkg-config librsvg2-dev libssl-dev perl`, Rust ≥ 1.94 and Node.js 22.

### Development tasks

| Task | Command |
|------|---------|
| Install frontend dependencies | `npm ci` |
| Run in development | `npx tauri dev` |
| Rust tests (+ regenerate TS bindings) | `cargo test --workspace` |
| Frontend tests / lint / types | `npm test` · `npm run lint` · `npm run typecheck` |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` |
| Build the `.deb` | `scripts/build-deb.sh` (adds copyright, changelog, manual, licences and guides; runs lintian) → `target/release/bundle/deb/` |
| End-to-end tests | `cargo install tauri-driver` then `xvfb-run -a node e2e/smoke.mjs` and `e2e/connections.mjs` (needs `webkit2gtk-driver` and the test servers) |
| SSH integration tests | `scripts/test-servers.sh up` then `SSHM_TEST_SSH=1 cargo test --workspace` |
| Install test in a clean container | `sh scripts/install-test.sh ./workshell_*.deb` (as root inside the container) |
| OpenSSH test servers | `scripts/test-servers.sh up` / `down` |
| Upgrade / removal test | `scripts/upgrade-test.sh OLD.deb NEW.deb` (as root) |
| Same tests under Wayland | `scripts/wayland-run.sh node e2e/<suite>.mjs target/release/workshell` (needs `weston`, `xwayland`) |
| Security probes | `xvfb-run -a node e2e/security.mjs` |

The application refuses to run as root. Data lives in `~/.local/share/workshell`, logs in `~/.local/state/workshell/logs` (`SSHM_LOG=debug` for more detail).

Continuous integration: [`.github/workflows/ci.yml`](.github/workflows/ci.yml).

## Licence

WorkShell is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version. See [`LICENSE`](LICENSE). Bundled third-party components keep their own licences. The list is generated in `src/generated/third-party.json` and shipped in the package.

## Authorship and credits

- **Author and maintainer:** Sergio Alfaro Lorite. Copyright © 2026 Sergio Alfaro Lorite.
- **Built with:** Tauri, russh, SQLCipher, React, xterm.js, Lucide and the other open-source projects listed in the third-party licences.
