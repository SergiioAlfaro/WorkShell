//! Import of `~/.ssh/config` (ADR-11): read-only, one-shot, previewed.
//!
//! Every concrete alias (a `Host` pattern without wildcards or negation)
//! becomes a candidate. Its effective options are computed like OpenSSH:
//! all matching `Host` blocks are applied in file order and the first value
//! obtained for each option wins. `Match` blocks are not evaluated; they
//! and other unsupported directives are reported, never silently dropped.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::known_hosts::match_pattern_list;

const MAX_INCLUDE_DEPTH: usize = 8;
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Options WorkShell can import.
const SUPPORTED: &[&str] = &[
    "hostname",
    "port",
    "user",
    "identityfile",
    "proxyjump",
    "serveraliveinterval",
    "compression",
    "connecttimeout",
    "forwardagent",
    "identitiesonly",
];
/// Options that are understood and safely ignored (they do not change
/// which server or identity is used).
const IGNORED: &[&str] = &[
    "addkeystoagent",
    "hashknownhosts",
    "visualhostkey",
    "loglevel",
    "serveralivecountmax",
    "tcpkeepalive",
    "usekeychain",
    "controlmaster",
    "controlpath",
    "controlpersist",
    "preferredauthentications",
    "stricthostkeychecking",
    "userknownhostsfile",
    "globalknownhostsfile",
    "updatehostkeys",
    "sendenv",
    "setenv",
    "requesttty",
    "remotecommand",
    "localforward",
    "remoteforward",
    "dynamicforward",
    "pubkeyacceptedalgorithms",
    "pubkeyacceptedkeytypes",
    "hostkeyalgorithms",
    "kexalgorithms",
    "ciphers",
    "macs",
    "ipqos",
    "canonicalizehostname",
    "checkhostip",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCandidate {
    pub alias: String,
    pub host_name: String,
    pub port: u16,
    pub user: Option<String>,
    pub identity_file: Option<String>,
    /// Alias or `[user@]host[:port]` of a single jump host.
    pub proxy_jump: Option<String>,
    pub keepalive_seconds: Option<u32>,
    pub connect_timeout_seconds: Option<u32>,
    pub compression: bool,
    pub forward_agent: bool,
    /// File and line where the alias is declared.
    pub defined_at: String,
    pub warnings: Vec<ImportWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ImportWarning {
    /// A directive WorkShell does not apply (with its location).
    Unsupported {
        directive: String,
        location: String,
    },
    /// `Match` blocks are not evaluated.
    MatchIgnored {
        location: String,
    },
    /// Several jumps (`a,b`) or `ProxyCommand`: not supported yet.
    ProxyUnsupported {
        value: String,
    },
    /// Several IdentityFile values: only the first is imported.
    ExtraIdentityFiles {
        count: usize,
    },
    /// `%` tokens other than `%d`, `%u`, `%h`, `%%` left as written.
    UnexpandedToken {
        value: String,
    },
    InvalidValue {
        directive: String,
        value: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub candidates: Vec<ImportCandidate>,
    /// File-level problems (unreadable includes, include loops, Match blocks).
    pub warnings: Vec<ImportWarning>,
    pub files_read: Vec<String>,
}

#[derive(Debug, Clone)]
struct Directive {
    key: String,
    value: String,
    location: String,
}

#[derive(Debug, Clone)]
enum Block {
    Host {
        patterns: Vec<String>,
        location: String,
        directives: Vec<Directive>,
    },
    Match,
}

struct Parser {
    home: PathBuf,
    blocks: Vec<Block>,
    warnings: Vec<ImportWarning>,
    files: Vec<String>,
}

/// Splits a line into keyword and arguments (supports `key=value` and quotes).
fn tokenize(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (key, rest) = match line.find(|c: char| c.is_whitespace() || c == '=') {
        Some(i) => (
            &line[..i],
            line[i..].trim_start_matches(|c: char| c.is_whitespace() || c == '='),
        ),
        None => (line, ""),
    };
    let mut args = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    for c in rest.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    Some((key.to_ascii_lowercase(), args))
}

impl Parser {
    fn read_file(&mut self, path: &Path, depth: usize) {
        if depth > MAX_INCLUDE_DEPTH {
            self.warnings.push(ImportWarning::Unsupported {
                directive: "include".into(),
                location: format!("{} (too deep)", path.display()),
            });
            return;
        }
        let text = match std::fs::metadata(path) {
            Ok(m) if m.len() <= MAX_FILE_BYTES => std::fs::read_to_string(path).unwrap_or_default(),
            _ => return,
        };
        self.files.push(path.display().to_string());
        for (i, raw) in text.lines().enumerate() {
            let Some((key, args)) = tokenize(raw) else {
                continue;
            };
            let location = format!("{}:{}", path.display(), i + 1);
            match key.as_str() {
                "host" => self.blocks.push(Block::Host {
                    patterns: args,
                    location,
                    directives: vec![],
                }),
                "match" => {
                    self.warnings.push(ImportWarning::MatchIgnored { location });
                    self.blocks.push(Block::Match);
                }
                "include" => {
                    for pattern in args {
                        for file in self.expand_include(&pattern) {
                            self.read_file(&file, depth + 1);
                        }
                    }
                }
                _ => {
                    let value = args.join(" ");
                    let d = Directive {
                        key,
                        value,
                        location,
                    };
                    match self.blocks.last_mut() {
                        Some(Block::Host { directives, .. }) => directives.push(d),
                        Some(Block::Match) => {} // inside Match: not evaluated
                        None => {
                            // Before any Host: applies to every host.
                            self.blocks.push(Block::Host {
                                patterns: vec!["*".into()],
                                location: d.location.clone(),
                                directives: vec![d],
                            });
                        }
                    }
                }
            }
        }
    }

    /// `Include` paths are relative to `~/.ssh`; simple `*` globs in the
    /// last component are supported.
    fn expand_include(&self, pattern: &str) -> Vec<PathBuf> {
        let expanded = expand_tilde(pattern, &self.home);
        let path = if Path::new(&expanded).is_absolute() {
            PathBuf::from(expanded)
        } else {
            self.home.join(".ssh").join(expanded)
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !name.contains('*') && !name.contains('?') {
            return vec![path];
        }
        let dir = path.parent().unwrap_or(Path::new("/"));
        let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .filter(|e| {
                        match_pattern_list(
                            std::slice::from_ref(&name),
                            &e.file_name().to_string_lossy(),
                        )
                    })
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }
}

fn expand_tilde(s: &str, home: &Path) -> String {
    if let Some(rest) = s.strip_prefix("~/") {
        home.join(rest).display().to_string()
    } else if s == "~" {
        home.display().to_string()
    } else {
        s.to_owned()
    }
}

fn is_concrete(pattern: &str) -> bool {
    !pattern.contains(['*', '?', '!'])
}

/// Builds the preview from `~/.ssh/config` (or another file).
pub fn preview(config: &Path, home: &Path) -> ImportPreview {
    let mut p = Parser {
        home: home.to_owned(),
        blocks: vec![],
        warnings: vec![],
        files: vec![],
    };
    p.read_file(config, 0);

    let mut seen = BTreeSet::new();
    let mut candidates = vec![];
    for block in &p.blocks {
        let Block::Host {
            patterns, location, ..
        } = block
        else {
            continue;
        };
        for alias in patterns.iter().filter(|a| is_concrete(a)) {
            if seen.insert(alias.to_ascii_lowercase()) {
                candidates.push(resolve(alias, location, &p.blocks, home));
            }
        }
    }
    ImportPreview {
        candidates,
        warnings: p.warnings,
        files_read: p.files,
    }
}

fn resolve(alias: &str, defined_at: &str, blocks: &[Block], home: &Path) -> ImportCandidate {
    let mut c = ImportCandidate {
        alias: alias.to_owned(),
        host_name: alias.to_owned(),
        port: 22,
        user: None,
        identity_file: None,
        proxy_jump: None,
        keepalive_seconds: None,
        connect_timeout_seconds: None,
        compression: false,
        forward_agent: false,
        defined_at: defined_at.to_owned(),
        warnings: vec![],
    };
    let mut set = BTreeSet::new(); // first value wins
    let mut identities = 0usize;
    for block in blocks {
        let Block::Host {
            patterns,
            directives,
            ..
        } = block
        else {
            continue;
        };
        if !match_pattern_list(patterns, alias) {
            continue;
        }
        for d in directives {
            if d.key == "identityfile" {
                identities += 1;
            }
            if !set.insert(d.key.clone()) {
                continue;
            }
            apply(&mut c, d, home);
        }
    }
    if identities > 1 {
        c.warnings.push(ImportWarning::ExtraIdentityFiles {
            count: identities - 1,
        });
    }
    c
}

fn apply(c: &mut ImportCandidate, d: &Directive, home: &Path) {
    let v = d.value.trim();
    let invalid = || ImportWarning::InvalidValue {
        directive: d.key.clone(),
        value: v.to_owned(),
    };
    match d.key.as_str() {
        "hostname" => {
            c.host_name = expand_tokens(v, &c.alias, c.user.as_deref(), home, &mut c.warnings)
        }
        "port" => match v.parse::<u16>() {
            Ok(p) if p > 0 => c.port = p,
            _ => c.warnings.push(invalid()),
        },
        "user" => c.user = Some(v.to_owned()),
        "identityfile" => {
            let p = expand_tokens(v, &c.alias, c.user.as_deref(), home, &mut c.warnings);
            c.identity_file = Some(expand_tilde(&p, home));
        }
        "proxyjump" => {
            if v.eq_ignore_ascii_case("none") {
            } else if v.contains(',') {
                c.warnings.push(ImportWarning::ProxyUnsupported {
                    value: v.to_owned(),
                });
            } else {
                c.proxy_jump = Some(v.to_owned());
            }
        }
        "proxycommand" => c.warnings.push(ImportWarning::ProxyUnsupported {
            value: v.to_owned(),
        }),
        "serveraliveinterval" => match v.parse::<u32>() {
            Ok(s) => c.keepalive_seconds = Some(s),
            Err(_) => c.warnings.push(invalid()),
        },
        "connecttimeout" => match v.parse::<u32>() {
            Ok(s) => c.connect_timeout_seconds = Some(s),
            Err(_) => c.warnings.push(invalid()),
        },
        "compression" => c.compression = v.eq_ignore_ascii_case("yes"),
        "forwardagent" => {
            c.forward_agent = v.eq_ignore_ascii_case("yes");
            // WorkShell never forwards the agent (SECURITY §7): say so.
            if c.forward_agent {
                c.warnings.push(ImportWarning::Unsupported {
                    directive: "ForwardAgent".to_owned(),
                    location: d.location.clone(),
                });
            }
        }
        "identitiesonly" => {}
        k if SUPPORTED.contains(&k) || IGNORED.contains(&k) => {}
        k => c.warnings.push(ImportWarning::Unsupported {
            directive: k.to_owned(),
            location: d.location.clone(),
        }),
    }
}

/// Expands `%h` (alias as host), `%u`/`%r` (user), `%d` (home) and `%%`.
fn expand_tokens(
    v: &str,
    alias: &str,
    user: Option<&str>,
    home: &Path,
    warnings: &mut Vec<ImportWarning>,
) -> String {
    let mut out = String::new();
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('h') => out.push_str(alias),
            Some('u') | Some('r') => match user {
                Some(u) => out.push_str(u),
                None => {
                    warnings.push(ImportWarning::UnexpandedToken {
                        value: v.to_owned(),
                    });
                    out.push_str("%u");
                }
            },
            Some('d') => out.push_str(&home.display().to_string()),
            Some('%') => out.push('%'),
            Some(other) => {
                warnings.push(ImportWarning::UnexpandedToken {
                    value: v.to_owned(),
                });
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(main: &str, extra: &[(&str, &str)]) -> (tempfile::TempDir, ImportPreview) {
        let home = tempfile::tempdir().unwrap();
        let ssh = home.path().join(".ssh");
        std::fs::create_dir_all(ssh.join("conf.d")).unwrap();
        std::fs::write(ssh.join("config"), main).unwrap();
        for (name, text) in extra {
            std::fs::write(ssh.join(name), text).unwrap();
        }
        let p = preview(&ssh.join("config"), home.path());
        (home, p)
    }

    #[test]
    fn effective_options_first_value_wins() {
        let (_h, p) = setup(
            "Host web\n  HostName 10.0.0.5\n  Port 2222\n\nHost *\n  User admin\n  Port 22\n  ServerAliveInterval 30\n",
            &[],
        );
        assert_eq!(p.candidates.len(), 1);
        let c = &p.candidates[0];
        assert_eq!(
            (c.alias.as_str(), c.host_name.as_str(), c.port),
            ("web", "10.0.0.5", 2222)
        );
        assert_eq!(c.user.as_deref(), Some("admin"));
        assert_eq!(c.keepalive_seconds, Some(30));
    }

    #[test]
    fn forward_agent_is_never_applied_and_says_so() {
        let (_h, p) = setup(
            "Host jump\n  HostName 10.0.0.9\n  ForwardAgent yes\nHost plain\n  ForwardAgent no\n",
            &[],
        );
        let jump = &p.candidates[0];
        assert!(jump.forward_agent);
        assert!(jump
            .warnings
            .iter()
            .any(|w| matches!(w, ImportWarning::Unsupported { directive, .. } if directive == "ForwardAgent")));
        assert!(p.candidates[1].warnings.is_empty());
    }

    #[test]
    fn wildcards_negation_and_match_are_not_candidates() {
        let (_h, p) = setup(
            "Host *.lan !secret.lan\n  User lanuser\nHost a.lan b.lan\nMatch host x\n  User ignored\nHost c\n",
            &[],
        );
        let aliases: Vec<_> = p.candidates.iter().map(|c| c.alias.as_str()).collect();
        assert_eq!(aliases, ["a.lan", "b.lan", "c"]);
        assert_eq!(p.candidates[0].user.as_deref(), Some("lanuser"));
        assert!(p.candidates[2].user.is_none(), "Match block not applied");
        assert!(matches!(p.warnings[0], ImportWarning::MatchIgnored { .. }));
    }

    #[test]
    fn include_with_glob_relative_to_ssh_dir() {
        let (h, p) = setup(
            "Include conf.d/*.conf\nHost main\n",
            &[
                ("conf.d/a.conf", "Host from-a\n  HostName a.example\n"),
                ("conf.d/b.conf", "Host from-b\n"),
            ],
        );
        let aliases: Vec<_> = p.candidates.iter().map(|c| c.alias.as_str()).collect();
        assert_eq!(aliases, ["from-a", "from-b", "main"]);
        assert!(p.files_read.iter().any(|f| f.ends_with("a.conf")));
        drop(h);
    }

    #[test]
    fn include_loop_is_bounded() {
        let (_h, p) = setup("Include config\nHost x\n", &[]);
        assert_eq!(p.candidates.len(), 1);
        assert!(p.warnings.iter().any(
            |w| matches!(w, ImportWarning::Unsupported { directive, .. } if directive == "include")
        ));
    }

    #[test]
    fn identity_tokens_proxyjump_and_warnings() {
        let (h, p) = setup(
            "Host db\n  User root\n  IdentityFile ~/.ssh/id_%u_%h\n  IdentityFile ~/.ssh/second\n  ProxyJump bastion\n  LocalCommand echo\n  Port=abc\nHost multi\n  ProxyJump a,b\nHost cmd\n  ProxyCommand nc %h %p\n",
            &[],
        );
        let db = &p.candidates[0];
        assert_eq!(
            db.identity_file.as_deref(),
            Some(h.path().join(".ssh/id_root_db").to_str().unwrap())
        );
        assert_eq!(db.proxy_jump.as_deref(), Some("bastion"));
        assert!(
            db.warnings
                .contains(&ImportWarning::ExtraIdentityFiles { count: 1 })
        );
        assert!(db.warnings.iter().any(|w| matches!(w, ImportWarning::Unsupported { directive, .. } if directive == "localcommand")));
        assert!(db.warnings.iter().any(
            |w| matches!(w, ImportWarning::InvalidValue { directive, .. } if directive == "port")
        ));
        assert!(matches!(
            p.candidates[1].warnings[0],
            ImportWarning::ProxyUnsupported { .. }
        ));
        assert!(matches!(
            p.candidates[2].warnings[0],
            ImportWarning::ProxyUnsupported { .. }
        ));
    }

    #[test]
    fn quoted_values_and_equals() {
        let (_h, p) = setup(
            "Host q\n  IdentityFile \"/path with spaces/key\"\n  User=alice\n",
            &[],
        );
        assert_eq!(
            p.candidates[0].identity_file.as_deref(),
            Some("/path with spaces/key")
        );
        assert_eq!(p.candidates[0].user.as_deref(), Some("alice"));
    }

    #[test]
    fn file_is_never_modified() {
        let (h, _) = setup("Host a\n", &[]);
        let path = h.path().join(".ssh/config");
        let before = std::fs::read(&path).unwrap();
        let _ = preview(&path, h.path());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    proptest::proptest! {
        #[test]
        fn never_panics(s in "\\PC{0,400}") {
            let dir = tempfile::tempdir().unwrap();
            let f = dir.path().join("c");
            std::fs::write(&f, &s).unwrap();
            let _ = preview(&f, dir.path());
        }
    }
}
