//! OpenSSH `known_hosts` handling (SECURITY §6).
//!
//! Reads the system and user files (never writes them unless the user
//! explicitly asks to add an accepted key to `~/.ssh/known_hosts`) and owns
//! an application file in the same format. Supports plain and hashed
//! (`|1|salt|hash`) host names, `[host]:port`, comma lists, `*`/`?`
//! wildcards, `!` negation and the `@revoked` / `@cert-authority` markers.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use hmac::{Hmac, KeyInit, Mac};
use russh::keys::{HashAlg, PublicKey};
use serde::Serialize;
use sha1::Sha1;
use sshm_core::fsutil;

/// Where an entry was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// `/etc/ssh/ssh_known_hosts` (read-only).
    System,
    /// `~/.ssh/known_hosts` and `known_hosts2` (read-only unless the user asks).
    User,
    /// WorkShell's own file (read-write).
    App,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    None,
    Revoked,
    CertAuthority,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub source: Source,
    pub path: PathBuf,
    /// 1-based line number in `path`.
    pub line: usize,
    marker: Marker,
    hosts: HostField,
    pub key: PublicKey,
}

#[derive(Debug, Clone)]
enum HostField {
    Patterns(Vec<String>),
    Hashed { salt: Vec<u8>, hash: Vec<u8> },
}

/// Result of checking a server key.
#[derive(Debug, Clone)]
pub enum Verdict {
    /// The key is recorded for this host.
    Known { source: Source },
    /// A key of the same type is recorded and it is different.
    Changed { recorded: Box<Entry> },
    /// The key is explicitly revoked.
    Revoked { entry: Box<Entry> },
    /// No key of this type is recorded for this host.
    Unknown { other_types_known: bool },
}

/// `host` for port 22, `[host]:port` otherwise (OpenSSH convention).
pub fn host_token(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_owned()
    } else {
        format!("[{host}]:{port}")
    }
}

pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

/// OpenSSH glob match: `*` any sequence, `?` one character.
fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Comma list with negation: any negated match excludes, otherwise one
/// positive match is required (ssh `match_hostname` semantics).
pub(crate) fn match_pattern_list(patterns: &[String], candidate: &str) -> bool {
    let candidate = candidate.to_ascii_lowercase();
    let mut matched = false;
    for p in patterns {
        let p = p.to_ascii_lowercase();
        if let Some(neg) = p.strip_prefix('!') {
            if glob(neg, &candidate) {
                return false;
            }
        } else if glob(&p, &candidate) {
            matched = true;
        }
    }
    matched
}

fn hash_host(salt: &[u8], token: &str) -> Vec<u8> {
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(salt).expect("any key length");
    mac.update(token.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

impl Entry {
    fn matches_host(&self, token: &str) -> bool {
        match &self.hosts {
            HostField::Patterns(p) => match_pattern_list(p, token),
            HostField::Hashed { salt, hash } => {
                hash_host(salt, &token.to_ascii_lowercase()) == *hash
            }
        }
    }

    /// Host field as written in the file (hashed entries show `(hashed)`).
    pub fn host_display(&self) -> String {
        match &self.hosts {
            HostField::Patterns(p) => p.join(","),
            HostField::Hashed { .. } => "(hashed)".into(),
        }
    }

    pub fn is_hashed(&self) -> bool {
        matches!(self.hosts, HostField::Hashed { .. })
    }

    pub fn is_marked(&self) -> bool {
        self.marker != Marker::None
    }
}

/// Parses one line. Comments, blank lines and malformed lines yield `None`
/// (malformed lines are ignored, like OpenSSH does).
fn parse_line(source: Source, path: &Path, line_no: usize, line: &str) -> Option<Entry> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let mut fields = line.split_whitespace();
    let mut first = fields.next()?;
    let marker = match first {
        "@revoked" => Marker::Revoked,
        "@cert-authority" => Marker::CertAuthority,
        s if s.starts_with('@') => return None,
        _ => Marker::None,
    };
    if marker != Marker::None {
        first = fields.next()?;
    }
    let hosts = if let Some(rest) = first.strip_prefix("|1|") {
        let (salt, hash) = rest.split_once('|')?;
        HostField::Hashed {
            salt: B64.decode(salt).ok()?,
            hash: B64.decode(hash).ok()?,
        }
    } else {
        HostField::Patterns(
            first
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    };
    let algo = fields.next()?;
    let b64 = fields.next()?;
    let key = PublicKey::from_openssh(&format!("{algo} {b64}")).ok()?;
    Some(Entry {
        source,
        path: path.to_owned(),
        line: line_no,
        marker,
        hosts,
        key,
    })
}

pub fn parse(source: Source, path: &Path, text: &str) -> Vec<Entry> {
    text.lines()
        .enumerate()
        .filter_map(|(i, l)| parse_line(source, path, i + 1, l))
        .collect()
}

/// The set of files consulted, in OpenSSH order.
#[derive(Debug, Clone)]
pub struct KnownHosts {
    files: Vec<(Source, PathBuf)>,
    app_file: PathBuf,
    user_file: Option<PathBuf>,
}

impl KnownHosts {
    /// Standard locations plus the application's own file.
    pub fn standard(app_file: PathBuf) -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut files = vec![(Source::System, PathBuf::from("/etc/ssh/ssh_known_hosts"))];
        let user_file = home.as_ref().map(|h| h.join(".ssh/known_hosts"));
        if let Some(h) = &home {
            files.push((Source::User, h.join(".ssh/known_hosts")));
            files.push((Source::User, h.join(".ssh/known_hosts2")));
        }
        files.push((Source::App, app_file.clone()));
        Self {
            files,
            app_file,
            user_file,
        }
    }

    /// Explicit files (tests).
    pub fn with_files(system: Option<PathBuf>, user: Option<PathBuf>, app_file: PathBuf) -> Self {
        let mut files = vec![];
        if let Some(s) = system {
            files.push((Source::System, s));
        }
        if let Some(u) = &user {
            files.push((Source::User, u.clone()));
        }
        files.push((Source::App, app_file.clone()));
        Self {
            files,
            app_file,
            user_file: user,
        }
    }

    pub fn app_file(&self) -> &Path {
        &self.app_file
    }

    /// All readable entries (missing files are skipped).
    pub fn entries(&self) -> Vec<Entry> {
        self.files
            .iter()
            .filter_map(|(src, p)| std::fs::read_to_string(p).ok().map(|t| parse(*src, p, &t)))
            .flatten()
            .collect()
    }

    pub fn check(&self, host: &str, port: u16, key: &PublicKey) -> Verdict {
        let token = host_token(host, port);
        let entries: Vec<Entry> = self
            .entries()
            .into_iter()
            .filter(|e| e.matches_host(&token))
            .collect();

        // A revoked key is rejected whatever else says.
        if let Some(e) = entries
            .iter()
            .find(|e| e.marker == Marker::Revoked && e.key.key_data() == key.key_data())
        {
            return Verdict::Revoked {
                entry: Box::new(e.clone()),
            };
        }
        let plain: Vec<&Entry> = entries
            .iter()
            .filter(|e| e.marker == Marker::None)
            .collect();
        if let Some(e) = plain.iter().find(|e| e.key.key_data() == key.key_data()) {
            return Verdict::Known { source: e.source };
        }
        if let Some(e) = plain.iter().find(|e| e.key.algorithm() == key.algorithm()) {
            return Verdict::Changed {
                recorded: Box::new((*e).clone()),
            };
        }
        Verdict::Unknown {
            other_types_known: !plain.is_empty(),
        }
    }

    /// Records an accepted key in the application file and, if asked, in
    /// `~/.ssh/known_hosts` (hashed, as Debian and Ubuntu configure by
    /// default with `HashKnownHosts yes`).
    pub fn learn(
        &self,
        host: &str,
        port: u16,
        key: &PublicKey,
        also_user_file: bool,
    ) -> std::io::Result<()> {
        let token = host_token(host, port);
        let key_text = key_openssh(key)?;
        append_line(&self.app_file, &format!("{token} {key_text}"), true)?;
        if also_user_file && let Some(user) = &self.user_file {
            let salt: [u8; 20] = {
                let mut s = [0u8; 20];
                getrandom::fill(&mut s).map_err(|e| std::io::Error::other(e.to_string()))?;
                s
            };
            let hash = hash_host(&salt, &token.to_ascii_lowercase());
            append_line(
                user,
                &format!("|1|{}|{} {key_text}", B64.encode(salt), B64.encode(hash)),
                false,
            )?;
        }
        Ok(())
    }

    /// Removes one line from the application file. Entries of other files
    /// are never modified.
    pub fn remove_app_entry(
        &self,
        line: usize,
        expected_fingerprint: &str,
    ) -> std::io::Result<bool> {
        let text = match std::fs::read_to_string(&self.app_file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        let Some(entry) = parse(Source::App, &self.app_file, &text)
            .into_iter()
            .find(|e| e.line == line)
        else {
            return Ok(false);
        };
        // Guards against removing a different line if the file changed.
        if fingerprint(&entry.key) != expected_fingerprint {
            return Ok(false);
        }
        let kept: Vec<&str> = text
            .lines()
            .enumerate()
            .filter(|(i, _)| i + 1 != line)
            .map(|(_, l)| l)
            .collect();
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        fsutil::write_atomic_private(&self.app_file, out.as_bytes())?;
        Ok(true)
    }
}

fn key_openssh(key: &PublicKey) -> std::io::Result<String> {
    let mut k = key.clone();
    k.set_comment("");
    k.to_openssh()
        .map(|s| s.trim().to_owned())
        .map_err(|e| std::io::Error::other(e.to_string()))
}

fn append_line(path: &Path, line: &str, private: bool) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        if private {
            fsutil::ensure_private_dir(dir)?;
        } else {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
    }
    let existing = std::fs::read(path).unwrap_or_default();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    if !existing.is_empty() && !existing.ends_with(b"\n") {
        f.write_all(b"\n")?;
    }
    writeln!(f, "{line}")?;
    f.sync_all()
}

use std::os::unix::fs::DirBuilderExt;

#[cfg(test)]
mod tests {
    use super::*;

    // Real keys (generated for tests only).
    const ED1: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILnC/nlhMeEtMVlLImlJyUXrbnItDbFQy57RepZ8jDZV";
    const ED2: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEBUtXDhCfY9v5hHcBJLzRMyJuEO7Tt7sgCaoJXbdMIs";
    const ECDSA: &str = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBG203IWgml+qJJjhZYqk5TxA7eN+RzdGFOxhX5ivk5HeaBZondcNi2bD/Iic5+vPsfmp4TB9iWQnNOlEi0phkso=";

    fn key(s: &str) -> PublicKey {
        PublicKey::from_openssh(s).unwrap()
    }

    fn kh(dir: &tempfile::TempDir, user: &str) -> KnownHosts {
        let u = dir.path().join("user_known_hosts");
        std::fs::write(&u, user).unwrap();
        KnownHosts::with_files(None, Some(u), dir.path().join("app/known_hosts"))
    }

    #[test]
    fn glob_and_negation() {
        assert!(glob("*.example.com", "a.example.com"));
        assert!(glob("10.0.0.?", "10.0.0.7"));
        assert!(!glob("10.0.0.?", "10.0.0.17"));
        let list = vec!["*.lan".to_string(), "!secret.lan".to_string()];
        assert!(match_pattern_list(&list, "web.lan"));
        assert!(!match_pattern_list(&list, "secret.lan"));
        assert!(
            match_pattern_list(&["WEB".into()], "web"),
            "case-insensitive"
        );
    }

    #[test]
    fn plain_port_and_lists() {
        let dir = tempfile::tempdir().unwrap();
        let k = kh(
            &dir,
            &format!("# comment\nweb,10.0.0.5 {ED1}\n[db]:2222 {ED2}\ngarbage line\n"),
        );
        assert!(matches!(
            k.check("web", 22, &key(ED1)),
            Verdict::Known {
                source: Source::User
            }
        ));
        assert!(matches!(
            k.check("10.0.0.5", 22, &key(ED1)),
            Verdict::Known { .. }
        ));
        assert!(matches!(
            k.check("db", 2222, &key(ED2)),
            Verdict::Known { .. }
        ));
        assert!(matches!(
            k.check("db", 22, &key(ED2)),
            Verdict::Unknown {
                other_types_known: false
            }
        ));
        assert!(matches!(
            k.check("web", 22, &key(ED2)),
            Verdict::Changed { .. }
        ));
        assert!(matches!(
            k.check("web", 22, &key(ECDSA)),
            Verdict::Unknown {
                other_types_known: true
            }
        ));
    }

    #[test]
    fn hashed_entries() {
        // Hash generated with `ssh-keygen -H` semantics.
        let salt = [7u8; 20];
        let line = format!(
            "|1|{}|{} {ED1}",
            B64.encode(salt),
            B64.encode(hash_host(&salt, "[srv]:2200"))
        );
        let dir = tempfile::tempdir().unwrap();
        let k = kh(&dir, &line);
        assert!(matches!(
            k.check("srv", 2200, &key(ED1)),
            Verdict::Known { .. }
        ));
        assert!(matches!(
            k.check("SRV", 2200, &key(ED1)),
            Verdict::Known { .. }
        ));
        assert!(matches!(
            k.check("srv", 22, &key(ED1)),
            Verdict::Unknown { .. }
        ));
    }

    #[test]
    fn revoked_wins() {
        let dir = tempfile::tempdir().unwrap();
        let k = kh(&dir, &format!("web {ED1}\n@revoked * {ED1}\n"));
        assert!(matches!(
            k.check("web", 22, &key(ED1)),
            Verdict::Revoked { .. }
        ));
    }

    #[test]
    fn cert_authority_is_not_a_host_key() {
        let dir = tempfile::tempdir().unwrap();
        let k = kh(&dir, &format!("@cert-authority *.lan {ED1}\n"));
        assert!(matches!(
            k.check("a.lan", 22, &key(ED1)),
            Verdict::Unknown {
                other_types_known: false
            }
        ));
    }

    #[test]
    fn learn_writes_app_file_only_unless_asked() {
        let dir = tempfile::tempdir().unwrap();
        let k = kh(&dir, "");
        let user_before = std::fs::read(dir.path().join("user_known_hosts")).unwrap();
        k.learn("new", 2201, &key(ED1), false).unwrap();
        assert_eq!(
            std::fs::read(dir.path().join("user_known_hosts")).unwrap(),
            user_before,
            "user file untouched"
        );
        assert!(matches!(
            k.check("new", 2201, &key(ED1)),
            Verdict::Known {
                source: Source::App
            }
        ));
        assert!(fsutil::is_private_file(k.app_file()).unwrap());

        k.learn("other", 22, &key(ED2), true).unwrap();
        let user = std::fs::read_to_string(dir.path().join("user_known_hosts")).unwrap();
        assert!(user.starts_with("|1|"), "user file entry is hashed: {user}");
        assert!(!user.contains("other"));
        let only_user = KnownHosts::with_files(
            None,
            Some(dir.path().join("user_known_hosts")),
            dir.path().join("none"),
        );
        assert!(matches!(
            only_user.check("other", 22, &key(ED2)),
            Verdict::Known {
                source: Source::User
            }
        ));
    }

    #[test]
    fn remove_app_entry_checks_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let k = kh(&dir, "");
        k.learn("a", 22, &key(ED1), false).unwrap();
        k.learn("b", 22, &key(ED2), false).unwrap();
        assert!(
            !k.remove_app_entry(1, &fingerprint(&key(ED2))).unwrap(),
            "wrong fingerprint refused"
        );
        assert!(k.remove_app_entry(1, &fingerprint(&key(ED1))).unwrap());
        assert!(matches!(
            k.check("a", 22, &key(ED1)),
            Verdict::Unknown { .. }
        ));
        assert!(matches!(k.check("b", 22, &key(ED2)), Verdict::Known { .. }));
    }

    proptest::proptest! {
        #[test]
        fn parser_never_panics(s in "\\PC{0,300}") {
            let _ = parse(Source::User, Path::new("x"), &s);
        }
        #[test]
        fn glob_never_panics(p in "[*?a-c!]{0,12}", t in "[a-c.]{0,20}") {
            let _ = glob(&p, &t);
        }
    }
}
