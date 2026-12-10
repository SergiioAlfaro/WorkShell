//! The probe script: a fixed prelude plus one fixed snippet per source of the
//! catalogue. Nothing in it comes from the interface or the server; the only
//! variable part is a random nonce generated here, which delimits sections so
//! that file contents cannot be mistaken for markers.
//!
//! The script runs under `sh -c` (POSIX sh, dash, BusyBox ash). Files are read
//! with shell built-ins, so only `uname` and `df` (plus `free` or `uptime`
//! when a fallback is needed) start a process on the server.

use crate::model::Source;

const PRELUDE: &str = r#"LC_ALL=C; export LC_ALL; _n=@NONCE@
_b() { printf "@@%s begin %s\n" "$_n" "$1"; }
_e() { printf "\n@@%s end %s %s\n" "$_n" "$1" "$2"; }
_f() { _b "$1"; if [ -r "$2" ]; then while IFS= read -r _l || [ -n "$_l" ]; do printf "%s\n" "$_l"; done < "$2"; _e "$1" 0; else _e "$1" nofile; fi; }
_x() { _s=$1; shift; _b "$_s"; if command -v "$1" >/dev/null 2>&1; then "$@" 2>/dev/null; _e "$_s" $?; else _e "$_s" nocmd; fi; }
"#;

fn snippet(source: Source) -> &'static str {
    match source {
        // Only the "cpu" lines: the rest of /proc/stat can be very long.
        Source::ProcStat => {
            r#"_b stat; if [ -r /proc/stat ]; then while read -r _a _r; do case $_a in cpu*) printf "%s %s\n" "$_a" "$_r";; *) break;; esac; done < /proc/stat; _e stat 0; else _e stat nofile; fi"#
        }
        Source::ProcMeminfo => "_f meminfo /proc/meminfo",
        Source::Free => "_x free free -k",
        Source::DfPosix => "_x dfp df -P -k",
        Source::Df => "_x df df -k",
        Source::ProcUptime => "_f uptime /proc/uptime",
        Source::Uptime => "_x uptimecmd uptime",
        Source::ProcLoadavg => "_f loadavg /proc/loadavg",
        Source::OsRelease => "_f osrel /etc/os-release",
        Source::UsrLibOsRelease => "_f osrel2 /usr/lib/os-release",
        Source::Uname => "_x uname uname -s -n -r -m",
    }
}

/// A fresh random nonce (16 hex digits).
pub fn new_nonce() -> String {
    let mut b = [0u8; 8];
    // A predictable nonce only weakens the separation of sections, which the
    // parser does not rely on for safety; fall back to the clock.
    if getrandom::fill(&mut b).is_err() {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        b = (t as u64).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The command sent to the server for these sources. The nonce must be the
/// one produced by [`new_nonce`] (hex only).
pub fn command(sources: &[Source], nonce: &str) -> String {
    assert!(
        !nonce.is_empty() && nonce.bytes().all(|b| b.is_ascii_hexdigit()),
        "nonce must be hex"
    );
    let mut s = PRELUDE.replace("@NONCE@", nonce);
    for src in sources {
        s.push_str(snippet(*src));
        s.push('\n');
    }
    // Run under sh whatever the login shell is (bash, zsh, fish, tcsh…).
    format!("exec sh -c '{s}'")
}

/// Test helper: the nonce and sources of a command, if (and only if) it is
/// exactly what [`command`] produces for them.
#[cfg(test)]
pub(crate) fn decode(cmd: &str) -> Option<(String, Vec<Source>)> {
    let body = cmd.strip_prefix("exec sh -c '")?.strip_suffix('\'')?;
    let nonce = body.split("_n=").nth(1)?.split('\n').next()?.to_owned();
    let prelude = PRELUDE.replace("@NONCE@", &nonce);
    let rest = body.strip_prefix(&prelude)?;
    let sources = rest
        .lines()
        .map(|l| Source::ALL.into_iter().find(|s| snippet(*s) == l))
        .collect::<Option<Vec<_>>>()?;
    (command(&sources, &nonce) == cmd).then_some((nonce, sources))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_is_single_quoted_safely_and_fixed() {
        for src in Source::ALL {
            assert!(!snippet(src).contains('\''), "{src:?}");
            assert!(snippet(src).contains(src.id()), "{src:?}");
        }
        assert!(!PRELUDE.contains('\''));
        let c = command(&Source::ALL, "00ff");
        assert!(c.starts_with("exec sh -c '") && c.ends_with("'"));
        assert_eq!(c.matches('\'').count(), 2);
    }

    #[test]
    fn nonce_is_hex_and_changes() {
        let a = new_nonce();
        assert_eq!(a.len(), 16);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(a, new_nonce());
    }

    #[test]
    #[should_panic(expected = "nonce must be hex")]
    fn nonce_cannot_inject() {
        command(&[Source::Uname], "x; rm -rf /");
    }
}
