//! Phase 6 acceptance tests against the OpenSSH test servers
//! (`scripts/test-servers.sh up`, `SSHM_TEST_SSH=1`; the ones that change
//! containers also need `SSHM_TEST_DOCKER=1`).
//!
//! Servers: debian13 (2201), ubuntu2404 (2202), busybox (2206, BusyBox
//! userland and ash, standing in for Alpine) and monitor-lab (2207), which
//! the tests may break.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sshm_monitor::model::{Metric, Problem, Unavailable};
use sshm_monitor::{Runner, Sample, Sampler, Source};
use sshm_ssh::client::{
    AuthKind, BoxFuture, ConnectSpec, CredentialPrompt, HostKeyDecision, HostKeyPrompt,
    Interaction, SshSession, Step, StepStatus, connect,
};
use sshm_ssh::known_hosts::KnownHosts;

fn enabled(var: &str) -> bool {
    std::env::var(var).as_deref() == Ok("1")
}

macro_rules! require {
    ($($var:literal),+) => {
        $(if !enabled($var) {
            eprintln!("skipped: set {} (and run scripts/test-servers.sh up)", $var);
            return;
        })+
    };
}

struct Accept;
impl Interaction for Accept {
    fn host_key(&self, _: HostKeyPrompt) -> BoxFuture<HostKeyDecision> {
        Box::pin(async { HostKeyDecision::AcceptOnce })
    }
    fn credential(&self, _: CredentialPrompt) -> BoxFuture<Option<Vec<secrecy::SecretString>>> {
        Box::pin(async { None })
    }
    fn progress(&self, _: &str, _: Step, _: StepStatus) {}
}

async fn bob(port: u16) -> (SshSession, tempfile_dir::Dir) {
    let dir = tempfile_dir::Dir::new();
    let spec = ConnectSpec {
        label: format!("bob@{port}"),
        host: "127.0.0.1".into(),
        port,
        user: "bob".into(),
        auth_order: vec![AuthKind::PublicKey],
        key_path: Some(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../test/ssh-servers/.keys/bob"),
        ),
        password: None,
        passphrase: None,
        agent_socket: None,
        connect_timeout: Duration::from_secs(10),
        keepalive_interval: Duration::from_secs(10),
        compression: false,
        legacy_algorithms: false,
        jump: None,
        knock: None,
    };
    let kh = Arc::new(KnownHosts::with_files(None, None, dir.path().join("kh")));
    (connect(spec, kh, Arc::new(Accept)).await.unwrap(), dir)
}

/// Minimal temporary directory (avoids another dev-dependency).
mod tempfile_dir {
    pub struct Dir(std::path::PathBuf);
    impl Dir {
        pub fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "sshm-monitor-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        pub fn path(&self) -> &std::path::Path {
            &self.0
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

struct Ssh<'a> {
    s: &'a SshSession,
    execs: AtomicUsize,
}

impl Runner for Ssh<'_> {
    type Error = String;
    async fn run(&self, command: String) -> Result<Vec<u8>, String> {
        self.execs.fetch_add(1, Ordering::SeqCst);
        self.s
            .exec_output(&command, Duration::from_secs(10), 512 * 1024)
            .await
            .map(|(_, out)| out)
            .map_err(|e| e.to_string())
    }
}

fn docker(args: &[&str]) -> String {
    let o = std::process::Command::new("docker")
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "docker {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn container(port: u16) -> &'static str {
    match port {
        2201 => "sshm-test-debian13-1",
        2202 => "sshm-test-ubuntu2404-1",
        2206 => "sshm-test-busybox-1",
        2207 => "sshm-test-monitor-lab-1",
        _ => unreachable!(),
    }
}

/// Host-side aggregate CPU times (the containers share the kernel).
fn host_cpu() -> (u64, u64) {
    let s = std::fs::read_to_string("/proc/stat").unwrap();
    let f: Vec<u64> = s
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .skip(1)
        .map(|x| x.parse().unwrap())
        .collect();
    (f.iter().take(8).sum(), f[3] + f[4])
}

fn meminfo_kb(port: u16, key: &str) -> u64 {
    docker(&["exec", container(port), "cat", "/proc/meminfo"])
        .lines()
        .find(|l| l.starts_with(&format!("{key}:")))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn readings_match_the_servers_own_within_margin() {
    require!("SSHM_TEST_SSH", "SSHM_TEST_DOCKER");
    for port in [2201u16, 2202, 2206] {
        let (ssh, _d) = bob(port).await;
        let r = Ssh {
            s: &ssh,
            execs: AtomicUsize::new(0),
        };
        let mut sampler = Sampler::new();

        // Load one CPU for the duration of the test (a value away from 0
        // and 100 % makes the comparison meaningful).
        let c = container(port);
        docker(&[
            "exec",
            "-d",
            c,
            "timeout",
            "8",
            "sh",
            "-c",
            "while :; do :; done",
        ]);
        tokio::time::sleep(Duration::from_millis(500)).await;
        let first = sampler.sample(&r).await.unwrap();
        let h0 = host_cpu();
        assert_eq!(first.cpu, Metric::Pending, "{port}: first CPU reading");
        tokio::time::sleep(Duration::from_secs(3)).await;
        let s: Sample = sampler.sample(&r).await.unwrap();
        let h1 = host_cpu();
        let reference = 100.0 * (1.0 - (h1.1 - h0.1) as f64 / (h1.0 - h0.0) as f64);
        let cpu = s
            .cpu
            .value()
            .unwrap_or_else(|| panic!("{port}: {:?}", s.cpu));
        eprintln!(
            "{port}: cpu {:.1} % vs host {reference:.1} %",
            cpu.usage_percent
        );
        assert!(
            (cpu.usage_percent - reference).abs() <= 5.0,
            "{port}: CPU off by more than 5 points"
        );
        assert!(cpu.usage_percent > 10.0);
        // Stop the load before the next server.
        let _ = std::process::Command::new("docker")
            .args(["exec", c, "pkill", "-f", "while :; do :; done"])
            .status();

        // Memory against the server's own /proc/meminfo, read right after.
        let mem = s.memory.value().unwrap();
        let total = meminfo_kb(port, "MemTotal") * 1024;
        let avail = meminfo_kb(port, "MemAvailable") * 1024;
        let diff = (mem.available_bytes as f64 - avail as f64).abs() / total as f64 * 100.0;
        eprintln!(
            "{port}: available {} vs {} ({diff:.3} % of total)",
            mem.available_bytes, avail
        );
        assert_eq!(mem.total_bytes, total);
        assert!(diff <= 1.0, "{port}: memory off by more than 1 %");

        // Root filesystem against the server's df.
        let df = docker(&["exec", c, "df", "-P", "-k", "/"]);
        let row: Vec<u64> = df
            .lines()
            .nth(1)
            .unwrap()
            .split_whitespace()
            .skip(1)
            .take(3)
            .map(|x| x.parse().unwrap())
            .collect();
        let root = s
            .disks
            .value()
            .unwrap()
            .iter()
            .find(|d| d.mount_point == "/")
            .unwrap();
        assert_eq!(root.total_bytes, row[0] * 1024);
        let used_diff =
            (root.used_bytes as f64 - (row[1] * 1024) as f64).abs() / root.total_bytes as f64;
        assert!(used_diff < 0.01, "{port}: disk used");

        let up = *s.uptime_seconds.value().unwrap();
        let host_up: f64 = std::fs::read_to_string("/proc/uptime")
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!((up as f64 - host_up).abs() < 5.0);
        assert!(s.load.value().is_some());
        let sys = s.system.value().unwrap();
        assert!(sys.os.is_some() && sys.kernel.as_deref().unwrap().starts_with("Linux "));
        assert_eq!(
            sys.hostname.as_deref(),
            Some(match port {
                2201 => "debian13",
                2202 => "ubuntu2404",
                _ => "busybox",
            })
        );
        assert_eq!(
            r.execs.load(Ordering::SeqCst),
            2,
            "{port}: one exec per sample"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn busybox_sources_are_the_busybox_tools() {
    require!("SSHM_TEST_SSH");
    let (ssh, _d) = bob(2206).await;
    // The login shell is BusyBox ash and df/uname are BusyBox applets.
    let (_, out) = ssh
        .exec_output(
            "readlink /usr/local/bin/df; echo $0",
            Duration::from_secs(5),
            4096,
        )
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&out).contains("busybox"));
    let r = Ssh {
        s: &ssh,
        execs: AtomicUsize::new(0),
    };
    let s = Sampler::new().sample(&r).await.unwrap();
    assert!(matches!(
        s.disks,
        Metric::Available {
            source: Source::DfPosix,
            ..
        }
    ));
    assert!(matches!(
        s.memory,
        Metric::Available {
            source: Source::ProcMeminfo,
            ..
        }
    ));
}

/// Restores the lab container whatever happens.
struct Lab;
impl Lab {
    fn sh(cmd: &str) {
        docker(&["exec", "sshm-test-monitor-lab-1", "sh", "-c", cmd]);
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::process::Command::new("docker")
            .args([
                "exec",
                "sshm-test-monitor-lab-1",
                "sh",
                "-c",
                "umount /proc/meminfo 2>/dev/null; umount /proc/uptime 2>/dev/null; \
                 rm -f /usr/local/bin/free /usr/local/bin/df; \
                 for f in free df; do [ -e /usr/bin/$f.off ] && mv /usr/bin/$f.off /usr/bin/$f; done; true",
            ])
            .status();
    }
}

fn attempts(m: &Metric<impl std::fmt::Debug>) -> Vec<(Source, Problem)> {
    match m {
        Metric::Unavailable {
            reason: Unavailable::Sources { attempts },
        } => attempts
            .iter()
            .map(|a| (a.source, a.problem.clone()))
            .collect(),
        other => panic!("expected unavailable, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_sources_fall_back_then_become_unavailable() {
    require!("SSHM_TEST_SSH", "SSHM_TEST_DOCKER");
    let lab = Lab;
    drop(Lab); // start clean
    let (ssh, _d) = bob(2207).await;
    let r = Ssh {
        s: &ssh,
        execs: AtomicUsize::new(0),
    };
    let mut sampler = Sampler::new();
    let s = sampler.sample(&r).await.unwrap();
    assert!(matches!(
        s.memory,
        Metric::Available {
            source: Source::ProcMeminfo,
            ..
        }
    ));

    // /proc/meminfo hidden. procps `free` reads that file too, so memory
    // becomes unavailable with both reasons; never 0, never the old value.
    Lab::sh("mount --bind /dev/null /proc/meminfo");
    let s = sampler.sample(&r).await.unwrap();
    let mut got = attempts(&s.memory);
    got.sort_by_key(|(s, _)| *s as u8);
    assert_eq!(
        got,
        vec![
            (Source::ProcMeminfo, Problem::UnexpectedOutput),
            (Source::Free, Problem::Failed { code: "1".into() })
        ]
    );
    // A `free` that does not depend on it (BusyBox uses sysinfo(2)): the
    // fallback answers.
    Lab::sh("ln -s /bin/busybox /usr/local/bin/free");
    let s = sampler.sample(&r).await.unwrap();
    assert!(
        matches!(
            s.memory,
            Metric::Available {
                source: Source::Free,
                ..
            }
        ),
        "{:?}",
        s.memory
    );
    // Without any `free`: unavailable, command missing.
    Lab::sh("rm /usr/local/bin/free && mv /usr/bin/free /usr/bin/free.off");
    let s = sampler.sample(&r).await.unwrap();
    let mut got = attempts(&s.memory);
    got.sort_by_key(|(s, _)| *s as u8);
    assert_eq!(
        got,
        vec![
            (Source::ProcMeminfo, Problem::UnexpectedOutput),
            (Source::Free, Problem::CommandMissing)
        ]
    );

    // A df without -P (old BusyBox builds): plain `df -k` takes over.
    Lab::sh(
        "mv /usr/bin/df /usr/bin/df.off && printf '%s\\n' '#!/bin/sh' \
         'case \"$1\" in -P) echo invalid option >&2; exit 1;; esac' \
         'exec /usr/bin/df.off \"$@\"' > /usr/local/bin/df && chmod 755 /usr/local/bin/df",
    );
    let s = sampler.sample(&r).await.unwrap();
    assert!(
        matches!(
            s.disks,
            Metric::Available {
                source: Source::Df,
                ..
            }
        ),
        "{:?}",
        s.disks
    );
    // No df at all: both variants reported as missing.
    Lab::sh("rm /usr/local/bin/df");
    let s = sampler.sample(&r).await.unwrap();
    let mut got = attempts(&s.disks);
    got.sort_by_key(|(s, _)| *s as u8);
    assert_eq!(
        got,
        vec![
            (Source::DfPosix, Problem::CommandMissing),
            (Source::Df, Problem::CommandMissing)
        ]
    );

    // /proc/uptime hidden: procps uptime fails as well.
    Lab::sh("mount --bind /dev/null /proc/uptime");
    let s = sampler.sample(&r).await.unwrap();
    assert_eq!(attempts(&s.uptime_seconds).len(), 2);
    // The other metrics keep working.
    assert!(s.cpu.value().is_some() && s.system.value().is_some() && s.load.value().is_some());

    // Restored: the primary sources come back (after the retry period).
    drop(lab);
    for _ in 0..sshm_monitor::sampler::RETRY_PRIMARY_EVERY {
        sampler.sample(&r).await.unwrap();
    }
    let s = sampler.sample(&r).await.unwrap();
    assert!(matches!(
        s.memory,
        Metric::Available {
            source: Source::ProcMeminfo,
            ..
        }
    ));
    assert!(matches!(
        s.disks,
        Metric::Available {
            source: Source::DfPosix,
            ..
        }
    ));
}
