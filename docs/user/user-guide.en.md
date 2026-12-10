# WorkShell — User guide

WorkShell keeps your SSH servers in one place. With it you can:

- open real terminals on your servers;
- transfer files with SFTP or SCP;
- see a server's CPU, memory and disks without installing anything on it.

Everything it stores is encrypted with a master password that only you know.

WorkShell is free software, released under the GNU General Public License, version 3 or later.

**Contents:**

1. [Installation](#1-installation)
2. [First start](#2-first-start)
3. [Connections](#3-connections)
4. [Authentication](#4-authentication)
5. [Managing SSH keys](#5-managing-ssh-keys)
6. [Terminal](#6-terminal)
7. [File transfer (SFTP and SCP)](#7-file-transfer-sftp-and-scp)
8. [Remote monitor](#8-remote-monitor)
9. [Port knocking](#9-port-knocking)
10. [Bulk operations](#10-bulk-operations)
11. [History](#11-history)
12. [Backups and your data](#12-backups-and-your-data)
13. [Security](#13-security)
14. [Troubleshooting](#14-troubleshooting)

## 1. Installation

**Supported systems:** Debian 12 and 13, Ubuntu 24.04 and 26.04 (amd64), with a GNOME, KDE Plasma, Xfce or similar desktop, on Wayland or X11.

```sh
sudo apt install ./workshell_<version>_amd64.deb
```

`apt` installs the libraries it needs (WebKitGTK 4.1, GTK 3). WorkShell has its own SSH engine and does not need the `ssh` command. Installing `openssh-client` is still useful for `ssh-keygen` and `ssh-add` (§5).

Start it from the application menu (**WorkShell**, under Internet/Network) or with `workshell`. Run it as your normal user: it refuses to start as root.

| To… | Do this |
|---|---|
| Update | Install the new `.deb` the same way. Your data is kept and migrated automatically; a copy of the database is made before every migration. |
| Come from SSH Manager | WorkShell was called SSH Manager up to version 0.10.0. Install `workshell_<version>_amd64.deb`: it removes the `ssh-manager` package and, at its first start, takes over your data (the `ssh-manager` folders are renamed to `workshell`, with links left under the old names). Nothing is copied or deleted; your master password stays the same. Details: `docs/fase10/MIGRACION_WORKSHELL.md` (Spanish). |
| Remove | Run `sudo apt remove workshell` (or `purge`). Your data stays in your home folder (§10) until you delete it. |

## 2. First start

1. Choose your language. All eight languages (English, Spanish, Catalan, Galician, Basque, French, Italian, Portuguese) cover the whole interface. You can change it later in Settings → General.
2. Read how your data is protected.
3. Create a **master password** of at least 12 characters. A sentence of four or more unrelated words works well; the strength meter helps.

> **The master password cannot be recovered.** Nobody, not even the developers, can open your data without it. If you forget it, the only way out is to reset the application, which deletes its data. Your `~/.ssh` folder is never touched.

**Locking:**

- The application locks itself after 10 minutes without activity. You can change that, or turn it off, in Settings → Security.
- Lock it yourself with **Ctrl+L** or the **Lock** button.
- While it is locked, your SSH sessions and transfers keep running but their contents are hidden. You can close the sessions on lock instead (Settings → Security).

**Changing the master password:** Settings → Security → Change master password. Saved passwords, passphrases and history are kept; only the key that protects them is re-wrapped.

## 3. Connections

**New connection:** Connections → New connection. Enter a name, the server (IP address or domain), the port (22 by default) and the user. Then choose the authentication (§4).

**Importing `~/.ssh/config`:**

- Connections → Import `~/.ssh/config` reads your file and lets you pick the hosts to add.
- Your file is only read, never changed.
- Hosts with wildcards (`*`, `?`) and `Match` blocks are skipped. Unsupported options are listed with their line number.
- `ForwardAgent yes` is not applied: WorkShell never forwards your agent.

**Groups and favourites:**

- Organise servers in coloured groups and star the ones you use most. Favourites appear on the Dashboard.
- Mark a group as **sensitive** (for example, production): deleting its servers or their remote files then requires typing the server's name, and their terminal tabs carry a warning.

**Testing a connection:** **Test** checks each step without opening a session: name resolution, network, server identity, jump host, authentication, and SFTP/SCP availability.

**Jump host (ProxyJump):** a connection can go through another saved connection. The identity of every hop is verified.

**Advanced options:** connection timeout, keepalive interval, compression, and legacy algorithms (SHA-1). Use the last one only for very old servers; it shows a warning.

### Server identity (host keys)

The first time you connect to a server, WorkShell shows its **fingerprint**. Compare it with the one the server's administrator gives you, or with the output of `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` on the server. Only accept if they match.

- **Accept once** trusts the key for this session only.
- **Accept and remember** saves it. You can also add it to your own `~/.ssh/known_hosts`, so the system `ssh` trusts it too.

WorkShell also reads the system `known_hosts` and your `~/.ssh/known_hosts`, including hashed host names.

If a known server presents a **different key**, the connection is stopped and nothing is sent. That happens after a reinstallation, but it can also mean someone is intercepting the connection. If you are sure the change is legitimate:

- for a key saved by WorkShell: delete the old key in Settings → Known hosts;
- for a key in your `~/.ssh/known_hosts`: run `ssh-keygen -R <host>`.

Then connect again. Keys marked `@revoked` are always refused.

## 4. Authentication

A connection can have several methods, tried in the order you set until one works.

| Method | How it works | When to use it |
|---|---|---|
| **SSH agent** (recommended) | Uses the keys loaded in your agent (`ssh-add`, GNOME Keyring, KeePassXC…); the private key never leaves the agent | Whenever you have an agent: nothing secret is stored by WorkShell |
| **Private key** | Reads the key file you choose when connecting; asks for its passphrase if it has one | Keys not loaded in an agent |
| **Password** | The server's password | Servers without key login |
| **Keyboard-interactive** | Shows the server's questions (password, one-time code…) | Two-factor logins |

- **Saving secrets:**
  - Passwords and key passphrases are only saved if you tick the box, and always encrypted.
  - If they are not saved, WorkShell asks for them on each connection.
  - Saved secrets never reach the interface; the connection only shows «saved».
- **Repeated failures:** after three failed logins to the same server within five minutes, WorkShell asks before trying again. Many servers block an address after a few failures (fail2ban).

## 5. Managing SSH keys

WorkShell **never creates, copies, converts or modifies your keys**: it only reads the key file you choose, when connecting. Manage them with the standard OpenSSH tools (package `openssh-client`).

**Supported keys:** Ed25519 (recommended), ECDSA and RSA (the server must accept `rsa-sha2-256` or `rsa-sha2-512`), in OpenSSH or PEM format, with or without a passphrase. PuTTY `.ppk` files are not supported: convert them with `puttygen key.ppk -O private-openssh -o key`.

| Task | Command |
|---|---|
| Create a key with a passphrase | `ssh-keygen -t ed25519 -C "you@computer"` |
| Install the public key on a server | `ssh-copy-id -i ~/.ssh/id_ed25519.pub user@server` |
| Protect the private key | `chmod 600 ~/.ssh/id_ed25519` (WorkShell refuses unreadable files and warns about the error) |
| Load the key into the agent for this session | `ssh-add ~/.ssh/id_ed25519`, then choose «SSH agent» in the connection |
| List the keys in the agent | `ssh-add -l` |
| Change a key's passphrase | `ssh-keygen -p -f ~/.ssh/id_ed25519` (then update it in the connection if you saved it) |
| See a key's fingerprint | `ssh-keygen -lf ~/.ssh/id_ed25519.pub` |

## 6. Terminal

Open a terminal from a connection (**Open terminal**, or double-click it in the list). Each terminal is a tab; the tab and the header always show which server you are on, and sensitive servers show a warning.

| Action | Keys |
|---|---|
| New terminal on the same server | Ctrl+Shift+T |
| Close terminal | Ctrl+Shift+W (or Delete on the focused tab) |
| Next / previous terminal | Ctrl+Tab / Ctrl+Shift+Tab (or ←/→ on the tabs) |
| Rename tab | F2 on the tab, or double-click |
| Copy / paste | Ctrl+Shift+C / Ctrl+Shift+V |
| Search | Ctrl+Shift+F |
| Lock, even from a terminal | Ctrl+Shift+L |

- **Keyboard shortcuts:** shortcuts with Ctrl alone (Ctrl+C, Ctrl+D, Ctrl+L…) go to the server, as in any terminal.
- **Pasting:** pasting several lines asks first, because each line could run as a command.
- **Links:** they open in your browser only after you confirm, and only `http`/`https`.
- **Reconnecting:** if the connection drops, **Reconnect** opens a new shell on the same server.
- **Appearance:** font, size, cursor, colours and scrollback are in Settings → Terminal. The «Files of this server» entry in the context menu opens the file transfer screen on that server.

## 7. File transfer (SFTP and SCP)

The left panel shows your computer and the right panel the chosen server.

**Moving files:** copy between the panels with **Upload**/**Download**, **F5**, or by dragging between them.

**Other keys:**

| Key | Action |
|---|---|
| F2 | Rename |
| F7 | New folder |
| Delete | Delete (always asks first) |
| Enter | Open folder |
| Backspace | Parent folder |
| Ctrl+A | Select all |

- **Conflicts:** nothing is overwritten without asking. For each file you choose replace, skip or keep both, and can apply the choice to the rest.
- **The queue:**
  - It keeps running while you use other screens. Up to 3 transfers run at once (Settings → File transfer).
  - Transfers cut by a lost connection are retried automatically, up to 3 times.
  - Transfers cut by closing the application can be resumed.
- **What is not copied:**
  - Symbolic links are not followed, and special files are skipped.
  - Downloaded files never keep setuid/setgid bits.
  - The details of each transfer list anything skipped and why.
- **Deleting:** local deletions go to the trash when it is available. Remote deletions are permanent and always ask.
- **SFTP or SCP:**
  - SFTP is recommended and is the default.
  - Choose SCP in the connection's advanced options for servers without SFTP.
  - Without SFTP there is no folder browsing: you type the destination folder or the paths to download (**SCP-only mode**).

## 8. Remote monitor

Remote Monitor shows CPU, memory, swap, disks, uptime and load of the servers you are connected to.

- **Nothing to install:** it reads standard Linux files and commands (`/proc`, `df`). If something is missing on the server, the reason is shown next to the value.
- **Refresh:** every 5 seconds by default (Settings → Monitor and history, 2–60 s). It pauses while the screen is hidden or the application is locked.
- **Dashboard:** it shows the last sample of each server.
- **Supported systems:** only Linux servers are supported.

## 9. Port knocking

Some servers keep SSH closed until they receive a secret sequence of connection attempts on other ports («knocks»). WorkShell can send it before connecting.

**Set it up:** edit the connection and open the **Port knocking** tab.

1. Tick *Send a knock sequence before connecting*.
2. Add the ports in order and choose TCP or UDP for each one (up to 16). Example: TCP 7000, UDP 8000, TCP 9000.
3. If needed, adjust the pause between knocks (200 ms by default), the wait for the SSH port (3000 ms), the retries of the whole sequence (2) and the pause between retries (2000 ms).
4. Press **Test the sequence**: it sends it and checks whether the SSH port opens, without logging in. An open port does not guarantee that SSH works; use **Test** on the connection to check everything.

**When connecting:** the connection test and the progress show a *Port knocking* step with the current attempt. If the port stays closed after every attempt, you see «Port knocking did not open the SSH port» and no SSH connection is attempted. Host-key verification and authentication work exactly as before.

**Limits:**
- It cannot be combined with a jump host (the knocks would come from your computer, not from the jump host). Configure it on the jump host itself.
- Knocks go only to the server's first address and only to the configured ports. WorkShell never changes the server's firewall.
- The sequence is stored encrypted. It never appears in the history, the logs or connection exports.

## 10. Bulk operations

The **Bulk operations** section (Ctrl+7) runs a command, sends files or downloads files on several servers at once.

**1. Choose the servers.** Tick whole groups, single servers or both; untick a server of a group to leave it out. The summary shows how many there are. Selecting runs nothing.

**2. Prepare the operation.**
- *Commands:* type the command, how many servers at the same time (1–16, 4 by default) and the time limit per server (600 s). It runs as each connection's user, without a terminal; WorkShell never adds `sudo`. A red warning marks commands that look destructive.
- *Send files:* one absolute local path per line (or **Add files…** / **Add folders…**), a common destination folder and, if you want, a different one for some servers.
- *Download files:* remote paths, the same on every server, and a local folder. Each server gets its own subfolder named after the connection.
- For uploads and downloads you choose the protocol (SFTP or SCP, no automatic switch) and what to do when a file exists: skip it, overwrite it or keep both.

**3. Confirm.** The dialog shows the exact command (or the items and destinations) and the list of servers. If the command looks destructive or asks for privileges, or a server belongs to a sensitive group or connects as `root`, you must type the number of servers.

**4. Follow the result.** Every server has its state (Pending, Connecting, Running, Completed, Error, Cancelled) and, for commands, its standard output, its error output, the exit code and the duration. A command only counts as completed when it ends with code 0. **Cancel** stops the running and waiting servers. **Retry failed** prepares a new run with only those servers, which you confirm again.

**What is kept:** results are kept only until the application is closed or locked (locking cancels running commands). The history records counts and exit codes, never the command or its output. If the command history is on, the command is stored encrypted, unless it seems to contain a password or starts with a space.

## 11. History

History records every connection, transfer and security event:

- with search (server, path, file name, error code) and filters by date, category and result;
- with CSV or JSON export, and selective deletion.

Passwords and keys never appear in it.

**Command history** is off by default (Settings → Monitor and history):

- It records, encrypted, the lines you type in terminals, so you can search them later.
- It is approximate: nothing is recorded inside full-screen programs, or when what you type is not shown (passwords).
- Exporting it requires ticking a separate box.

## 12. Backups and your data

| What | Where |
|---|---|
| Encrypted database, key material, host keys you accepted | `~/.local/share/workshell/` |
| Logs (no secrets, no terminal contents) | `~/.local/state/workshell/logs/` |
| Cache (can be deleted) | `~/.cache/workshell/` |

**Backup:** Settings → Data on this computer → Encrypted backup. It writes a new folder with the database, the key material and the accepted host keys. Only your master password opens it.

**Restoring a backup:**

1. Close WorkShell.
2. Copy `workshell.db`, `vault.json` and `known_hosts` from the backup folder into `~/.local/share/workshell/`.
3. Start WorkShell and unlock with the master password that was in use when the backup was made.

**Exporting connections:** Settings → Data writes your connections and groups as JSON, without passwords, passphrases or keys. It is useful to move them to another computer or tool.

**Deleting everything:** Settings → Security → Reset WorkShell, or delete the three folders above while the application is closed.

## 13. Security

- **Encryption:**
  - The master password goes through Argon2id (memory-hard, about one second), which derives a key that protects a random data key.
  - The data key encrypts the whole database (SQLCipher) and, separately, every saved secret (XChaCha20-Poly1305).
- **Memory:** keys are kept in locked memory and wiped when the application locks. Other programs of the same user cannot read the application's memory.
- **No data leaves your computer:** WorkShell does not send data anywhere, has no telemetry and only connects to the servers you choose.
- **Host keys:** unknown host keys are always shown for confirmation. Changed keys stop the connection. There is no setting to disable these checks.
- **Nothing installed or changed elsewhere:**
  - Nothing is installed on your servers.
  - Your `~/.ssh` folder and system SSH configuration are only read.
  - The one exception is adding an accepted host key to `~/.ssh/known_hosts`, and only if you ask.
- **Notifications:** they name the server, never files.
- **Files:** data files are readable only by you (permissions 0600, folders 0700). The application refuses to run as root.

The full threat model is in `docs/fase1/SECURITY.md` in the source code.

## 14. Troubleshooting

| Problem | What to do |
|---|---|
| «WorkShell must not run as root» | Start it as your normal user, without `sudo`. |
| The window stays blank or flickers (some NVIDIA drivers or virtual machines) | Start it from a terminal with `WEBKIT_DISABLE_DMABUF_RENDERER=1 workshell`. If that helps, add the variable to your session. |
| Copy/paste in the terminal does not work on Wayland | Your session needs XWayland or a compositor with the data-control protocol (GNOME and KDE have XWayland). The application shows «Could not copy». |
| Forgot the master password | It cannot be recovered. On the unlock screen choose «Forgot the master password?» → reset, then add your servers again (or import `~/.ssh/config`). |
| «The server's identity has CHANGED» | See §3, Server identity. Never accept a change you cannot explain. |
| «Authentication failed with every configured method» | Check the user and method. For keys: `chmod 600 key` and that the server has the public key in `~/.ssh/authorized_keys`. For the agent: `ssh-add -l`. |
| «Try to log in again?» after failures | Three logins to that server failed within five minutes. Check the credentials before confirming, or the server may block you for a while. |
| «Could not resolve the server name» / «refused» / «timed out» | Check the address, the port, your network and the firewall. **Test** shows which step fails. |
| The server has no SFTP | Choose SCP in the connection; the server needs the `scp` program. |
| Remote Monitor shows «Not available» | The reason is shown next to each value (missing file or command). Only Linux servers are supported. |
| Notifications do not appear | Allow them for WorkShell in your desktop settings. They only appear when the window is not focused. |
| Anything else | Run `SSHM_LOG=debug workshell`, reproduce the problem and attach the latest file from `~/.local/state/workshell/logs/` to your report. Logs never contain secrets. |
