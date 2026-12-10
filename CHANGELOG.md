# Changelog

All notable changes to WorkShell (called SSH Manager up to 0.10.0). Generated from `src-tauri/packaging/changelog.json`, which also feeds the Debian and AppStream changelogs.

No official release has been published yet; versions below are development milestones.

## 0.11.0 — 2026-12-10

- SSH Manager is now called WorkShell (package workshell, command workshell, application id com.sergioalfaro.workshell) and has a new icon. No functional changes.
- At the first start the data of SSH Manager is taken over: its folders are renamed (the old names stay as links) and ssh-manager.db becomes workshell.db. Nothing is copied or deleted.
- The workshell package replaces ssh-manager (Conflicts/Replaces), so the menu shows a single entry.

## 0.10.0 — 2026-12-10

- Phase 9: optional port knocking per server (TCP/UDP sequence, pause, wait, retries, manual test); without it, connections behave as before.
- New «Bulk operations» section: one command on several servers with limited concurrency, per-server output and exit code, cancellation and retry; bulk upload and download with a fixed protocol and conflict policy.
- Spanish PDF documentation (docs/SSH_Manager_Documentation_ES.pdf).

## 0.9.1 — 2026-12-10

- Licence GPL-3.0-or-later; maintainer Sergio Alfaro Lorite; application id com.sergioalfaro.sshmanager; AppStream metadata.
- Interface completely translated into Spanish (side menu and settings included), with tests that catch missing or untranslated texts.
- Expanded user guides in English and Spanish; external validation guide; key-rotation plan for 1.x.

## 0.9.0 — 2026-12-10

- Phase 8: release candidate. Security review, lintian-clean package with copyright, changelog, manual page and third-party licences.
- User guide (installation, use, troubleshooting) in English and Spanish under /usr/share/doc/ssh-manager.
- Menu entry shows "SSH Manager" once; icons from 16 to 512 pixels.

## 0.8.0 — 2026-12-10

- Phase 7: customisable Dashboard, complete settings, terminal preferences, desktop notifications.
- Encrypted backup and connection export without secrets; Help/About with shortcuts and licences.
- Interface in eight languages; WCAG 2.1 AA audit; lower memory use.

## 0.7.0 — 2026-12-09

- Phase 6: agentless remote monitor, searchable history, optional encrypted command history.

## 0.6.0 — 2026-12-09

- Phase 5b: SCP transfers, SCP-only mode, persistent queue, automatic retries, parallel transfers.

## 0.5.0 — 2026-12-09

- Phase 5a: two-panel file browser and SFTP transfers with conflict handling.

## 0.4.0 — 2026-12-09

- Phase 4: SSH terminal with tabs, search, safe paste and links.

## 0.3.0 — 2026-12-09

- Phase 3: connections, groups, SSH sessions with host-key verification, ~/.ssh/config import.

## 0.2.0 — 2026-12-09

- Phase 2: encrypted vault and storage, application shell, settings, English and Spanish.
