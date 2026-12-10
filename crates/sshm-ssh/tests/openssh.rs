//! Integration tests against real OpenSSH servers (`scripts/test-servers.sh up`).
//! Skipped unless `SSHM_TEST_SSH=1`. They double as the Phase 3 russh spike.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use secrecy::SecretString;
use sshm_ssh::client::{
    AuthKind, BoxFuture, ConnectSpec, CredentialPrompt, HostKeyDecision, HostKeyOutcome,
    HostKeyPrompt, Interaction, SshError, Step, StepStatus, connect,
};
use sshm_ssh::known_hosts::KnownHosts;

const ALICE_PW: &str = "alice-test-password";
const RSA_PASSPHRASE: &str = "bob-rsa-passphrase";

fn enabled() -> bool {
    std::env::var("SSHM_TEST_SSH").as_deref() == Ok("1")
}

macro_rules! require_servers {
    () => {
        if !enabled() {
            eprintln!("skipped: set SSHM_TEST_SSH=1 and run scripts/test-servers.sh up");
            return;
        }
    };
}

fn keys_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/ssh-servers/.keys")
}

#[derive(Default)]
struct TestUi {
    decision: Mutex<Option<HostKeyDecision>>,
    answers: Mutex<Vec<Vec<String>>>,
    host_prompts: Mutex<Vec<HostKeyPrompt>>,
    cred_prompts: Mutex<Vec<String>>,
    steps: Mutex<Vec<(String, Step, StepStatus)>>,
}

impl TestUi {
    fn accepting() -> Arc<Self> {
        let ui = Self::default();
        *ui.decision.lock().unwrap() = Some(HostKeyDecision::AcceptAndSave {
            also_user_file: false,
        });
        Arc::new(ui)
    }
    fn with_answers(self: Arc<Self>, answers: &[&[&str]]) -> Arc<Self> {
        *self.answers.lock().unwrap() = answers
            .iter()
            .rev()
            .map(|a| a.iter().map(|s| s.to_string()).collect())
            .collect();
        self
    }
}

impl Interaction for TestUi {
    fn host_key(&self, prompt: HostKeyPrompt) -> BoxFuture<HostKeyDecision> {
        self.host_prompts.lock().unwrap().push(prompt);
        let d = self
            .decision
            .lock()
            .unwrap()
            .unwrap_or(HostKeyDecision::Reject);
        Box::pin(async move { d })
    }
    fn credential(&self, prompt: CredentialPrompt) -> BoxFuture<Option<Vec<SecretString>>> {
        self.cred_prompts.lock().unwrap().push(
            serde_json::to_value(&prompt).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
        let a = self.answers.lock().unwrap().pop();
        Box::pin(async move { a.map(|v| v.into_iter().map(SecretString::from).collect()) })
    }
    fn progress(&self, hop: &str, step: Step, status: StepStatus) {
        self.steps
            .lock()
            .unwrap()
            .push((hop.to_owned(), step, status));
    }
}

fn spec(port: u16, user: &str, auth: &[AuthKind]) -> ConnectSpec {
    ConnectSpec {
        label: format!("test:{port}"),
        host: "127.0.0.1".into(),
        port,
        user: user.into(),
        auth_order: auth.to_vec(),
        key_path: None,
        password: None,
        passphrase: None,
        agent_socket: None,
        connect_timeout: Duration::from_secs(10),
        keepalive_interval: Duration::from_secs(10),
        compression: false,
        legacy_algorithms: false,
        jump: None,
        knock: None,
    }
}

fn kh(dir: &tempfile::TempDir) -> Arc<KnownHosts> {
    Arc::new(KnownHosts::with_files(
        None,
        Some(dir.path().join("user_kh")),
        dir.path().join("app_kh"),
    ))
}

#[tokio::test]
async fn password_and_host_key_learning() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let k = kh(&dir);
    let mut s = spec(2201, "alice", &[AuthKind::Password]);
    s.password = Some(ALICE_PW.to_owned().into());
    let ui = TestUi::accepting();
    let sess = connect(s.clone(), k.clone(), ui.clone()).await.unwrap();
    assert_eq!(sess.host_key_outcome, HostKeyOutcome::AcceptedAndSaved);
    assert_eq!(sess.auth_method, AuthKind::Password);
    assert!(sess.host_key_fingerprint.starts_with("SHA256:"));
    assert_eq!(ui.host_prompts.lock().unwrap().len(), 1);
    assert!(
        ui.cred_prompts.lock().unwrap().is_empty(),
        "saved password used, nothing asked"
    );
    sess.close().await;

    // Second time: known, no prompt.
    let ui2 = Arc::new(TestUi::default()); // would reject if asked
    let sess = connect(s, k, ui2.clone()).await.unwrap();
    assert_eq!(sess.host_key_outcome, HostKeyOutcome::AlreadyKnown);
    assert!(ui2.host_prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn wrong_password_then_asked() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let mut s = spec(2201, "alice", &[AuthKind::Password]);
    s.password = Some("stale password".to_owned().into());
    let ui = TestUi::accepting().with_answers(&[&[ALICE_PW]]);
    connect(s, kh(&dir), ui.clone()).await.unwrap();
    assert_eq!(*ui.cred_prompts.lock().unwrap(), ["password"]);
}

#[tokio::test]
async fn auth_failure_and_cancel() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let ui = TestUi::accepting().with_answers(&[&["nope"]]);
    let e = connect(spec(2201, "alice", &[AuthKind::Password]), kh(&dir), ui)
        .await
        .unwrap_err();
    assert!(matches!(e, SshError::AuthFailed { .. }), "{e:?}");
    let ui = TestUi::accepting(); // no answers => cancel
    let e = connect(spec(2201, "alice", &[AuthKind::Password]), kh(&dir), ui)
        .await
        .unwrap_err();
    assert!(matches!(e, SshError::AuthCancelled), "{e:?}");
}

#[tokio::test]
async fn ed25519_key() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let mut s = spec(2202, "bob", &[AuthKind::PublicKey]);
    s.key_path = Some(keys_dir().join("bob"));
    let before = std::fs::read(keys_dir().join("bob")).unwrap();
    let sess = connect(s, kh(&dir), TestUi::accepting()).await.unwrap();
    assert_eq!(sess.auth_method, AuthKind::PublicKey);
    assert_eq!(
        std::fs::read(keys_dir().join("bob")).unwrap(),
        before,
        "key file untouched"
    );
}

#[tokio::test]
async fn rsa_key_with_passphrase() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let mut s = spec(2202, "bob", &[AuthKind::PublicKey]);
    s.key_path = Some(keys_dir().join("bob_rsa"));
    // Asked interactively after one wrong attempt.
    let ui = TestUi::accepting().with_answers(&[&["wrong"], &[RSA_PASSPHRASE]]);
    connect(s.clone(), kh(&dir), ui.clone()).await.unwrap();
    assert_eq!(
        *ui.cred_prompts.lock().unwrap(),
        ["passphrase", "passphrase"]
    );
    // Saved passphrase: nothing asked.
    s.passphrase = Some(RSA_PASSPHRASE.to_owned().into());
    let ui = TestUi::accepting();
    connect(s.clone(), kh(&dir), ui.clone()).await.unwrap();
    assert!(ui.cred_prompts.lock().unwrap().is_empty());
    // Three wrong answers.
    s.passphrase = None;
    let ui = TestUi::accepting().with_answers(&[&["a"], &["b"], &["c"]]);
    let e = connect(s, kh(&dir), ui).await.unwrap_err();
    assert!(
        matches!(
            e,
            SshError::KeyFile {
                reason: "wrong_passphrase"
            }
        ),
        "{e:?}"
    );
}

#[tokio::test]
async fn keyboard_interactive() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let ui = TestUi::accepting().with_answers(&[&[ALICE_PW]]);
    let sess = connect(
        spec(2201, "alice", &[AuthKind::KeyboardInteractive]),
        kh(&dir),
        ui.clone(),
    )
    .await
    .unwrap();
    assert_eq!(sess.auth_method, AuthKind::KeyboardInteractive);
    assert_eq!(*ui.cred_prompts.lock().unwrap(), ["keyboardInteractive"]);
}

#[tokio::test]
async fn ssh_agent() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("agent.sock");
    let mut agent = Command::new("ssh-agent")
        .arg("-D")
        .arg("-a")
        .arg(&sock)
        .spawn()
        .unwrap();
    for _ in 0..50 {
        if sock.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let added = Command::new("ssh-add")
        .arg(keys_dir().join("bob"))
        .env("SSH_AUTH_SOCK", &sock)
        .output()
        .unwrap();
    assert!(added.status.success(), "{added:?}");
    let mut s = spec(2202, "bob", &[AuthKind::Agent, AuthKind::Password]);
    s.agent_socket = Some(sock.clone());
    let res = connect(s.clone(), kh(&dir), TestUi::accepting()).await;
    agent.kill().ok();
    agent.wait().ok();
    assert_eq!(res.unwrap().auth_method, AuthKind::Agent);
    // Agent missing: falls through to the next method and reports it.
    s.agent_socket = Some(dir.path().join("missing.sock"));
    s.auth_order = vec![AuthKind::Agent];
    let e = connect(s, kh(&dir), TestUi::accepting()).await.unwrap_err();
    assert!(
        matches!(
            e,
            SshError::AuthFailed {
                agent_unavailable: true,
                ..
            }
        ),
        "{e:?}"
    );
}

#[tokio::test]
async fn rejected_and_changed_host_keys() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let mut s = spec(2201, "alice", &[AuthKind::Password]);
    s.password = Some(ALICE_PW.to_owned().into());
    // Rejected: nothing recorded.
    let e = connect(s.clone(), kh(&dir), Arc::new(TestUi::default()))
        .await
        .unwrap_err();
    assert!(matches!(e, SshError::HostKeyRejected));
    assert!(!dir.path().join("app_kh").exists());

    // Changed: a different ed25519 key recorded for this host.
    std::fs::write(
        dir.path().join("user_kh"),
        "[127.0.0.1]:2201 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIL7Zf3m5HkY9Qm3k7t8bVxq2l0W1n5h3b2c9v8x7y6z5\n",
    )
    .unwrap();
    let ui = TestUi::accepting();
    let e = connect(s, kh(&dir), ui.clone()).await.unwrap_err();
    match e {
        SshError::HostKeyChanged {
            recorded,
            presented,
            ..
        } => {
            assert_eq!(recorded.line, 1);
            assert_ne!(recorded.fingerprint, presented);
        }
        other => panic!("expected HostKeyChanged, got {other:?}"),
    }
    assert!(
        ui.host_prompts.lock().unwrap().is_empty(),
        "never offered to accept a changed key"
    );
}

#[tokio::test]
async fn hashed_known_hosts_from_openssh() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new("ssh-keyscan")
        .args(["-H", "-p", "2201", "127.0.0.1"])
        .output()
        .unwrap();
    std::fs::write(dir.path().join("user_kh"), &out.stdout).unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("|1|"));
    let mut s = spec(2201, "alice", &[AuthKind::Password]);
    s.password = Some(ALICE_PW.to_owned().into());
    let ui = Arc::new(TestUi::default());
    let sess = connect(s, kh(&dir), ui.clone()).await.unwrap();
    assert_eq!(sess.host_key_outcome, HostKeyOutcome::AlreadyKnown);
}

#[tokio::test]
async fn proxy_jump_verifies_both_hops() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let mut bastion = spec(2205, "alice", &[AuthKind::Password]);
    bastion.label = "bastion".into();
    bastion.password = Some(ALICE_PW.to_owned().into());
    let mut target = spec(22, "bob", &[AuthKind::PublicKey]);
    target.label = "internal".into();
    target.host = "internal".into();
    target.key_path = Some(keys_dir().join("bob"));
    target.jump = Some(Box::new(bastion));
    let ui = TestUi::accepting();
    let sess = connect(target, kh(&dir), ui.clone()).await.unwrap();
    let hosts: Vec<String> = ui
        .host_prompts
        .lock()
        .unwrap()
        .iter()
        .map(|p| format!("{}:{}", p.host, p.port))
        .collect();
    assert_eq!(hosts, ["127.0.0.1:2205", "internal:22"]);
    assert_eq!(
        sess.exec_status("hostname", Duration::from_secs(10))
            .await
            .unwrap(),
        Some(0)
    );
}

#[tokio::test]
async fn sftp_and_scp_availability() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    for (port, sftp, scp) in [(2201, true, true), (2203, false, true), (2204, true, false)] {
        let mut s = spec(port, "bob", &[AuthKind::PublicKey]);
        s.key_path = Some(keys_dir().join("bob"));
        let sess = connect(s, kh(&dir), TestUi::accepting()).await.unwrap();
        assert_eq!(
            sess.sftp_available(Duration::from_secs(5)).await,
            sftp,
            "sftp on {port}"
        );
        let st = sess
            .exec_status("command -v scp >/dev/null", Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(st == Some(0), scp, "scp on {port}");
    }
}

#[tokio::test]
async fn ten_simultaneous_sessions() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let k = kh(&dir);
    let mut tasks = vec![];
    for i in 0..10 {
        let port = [2201, 2202, 2205][i % 3];
        let mut s = spec(port, "bob", &[AuthKind::PublicKey]);
        s.key_path = Some(keys_dir().join("bob"));
        let k = k.clone();
        tasks.push(tokio::spawn(async move {
            connect(s, k, TestUi::accepting()).await
        }));
    }
    let mut sessions = vec![];
    for t in tasks {
        sessions.push(t.await.unwrap().unwrap());
    }
    // Close one; the others keep working.
    sessions.remove(0).close().await;
    for s in &sessions {
        assert_eq!(
            s.exec_status("true", Duration::from_secs(10))
                .await
                .unwrap(),
            Some(0)
        );
    }
}

#[tokio::test]
async fn refused_and_dns_errors() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let e = connect(
        spec(2299, "x", &[AuthKind::Password]),
        kh(&dir),
        TestUi::accepting(),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code(), "SSH_CONNECTION_REFUSED");
    let mut s = spec(22, "x", &[AuthKind::Password]);
    s.host = "does-not-exist.invalid".into();
    let e = connect(s, kh(&dir), TestUi::accepting()).await.unwrap_err();
    assert_eq!(e.code(), "SSH_DNS_FAILED");
}

/// Keepalive detects a frozen server. Pauses a container: run alone.
#[tokio::test]
#[ignore]
async fn keepalive_detects_dead_server() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let mut s = spec(2202, "bob", &[AuthKind::PublicKey]);
    s.key_path = Some(keys_dir().join("bob"));
    s.keepalive_interval = Duration::from_secs(8);
    let sess = connect(s, kh(&dir), TestUi::accepting()).await.unwrap();
    assert!(
        Command::new("docker")
            .args(["pause", "sshm-test-ubuntu2404-1"])
            .status()
            .unwrap()
            .success()
    );
    let start = Instant::now();
    while !sess.is_closed() && start.elapsed() < Duration::from_secs(60) {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Command::new("docker")
        .args(["unpause", "sshm-test-ubuntu2404-1"])
        .status()
        .unwrap();
    let took = start.elapsed();
    eprintln!("dead server detected after {took:?}");
    assert!(
        sess.is_closed() && took < Duration::from_secs(30),
        "took {took:?}"
    );
}

/// SFTP throughput compared with OpenSSH's sftp. Run with --ignored --nocapture.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn sftp_throughput_vs_openssh() {
    use tokio::io::AsyncWriteExt;
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("blob");
    let size: usize = 256 * 1024 * 1024;
    std::fs::write(&file, vec![0x5au8; size]).unwrap();

    let mut s = spec(2202, "bob", &[AuthKind::PublicKey]);
    s.key_path = Some(keys_dir().join("bob"));
    let sess = connect(s, kh(&dir), TestUi::accepting()).await.unwrap();
    let sftp = sess.sftp().await.unwrap();
    let data = tokio::fs::read(&file).await.unwrap();
    let start = Instant::now();
    let mut remote = sftp.create("/tmp/blob-russh").await.unwrap();
    for chunk in data.chunks(255 * 1024) {
        remote.write_all(chunk).await.unwrap();
    }
    remote.shutdown().await.unwrap();
    let russh_secs = start.elapsed().as_secs_f64();

    let kh_file = dir.path().join("ossh_kh");
    std::fs::write(
        &kh_file,
        Command::new("ssh-keyscan")
            .args(["-p", "2202", "127.0.0.1"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let batch = dir.path().join("batch");
    std::fs::write(
        &batch,
        format!("put {} /tmp/blob-openssh\n", file.display()),
    )
    .unwrap();
    let start = Instant::now();
    let st = Command::new("sftp")
        .args(["-q", "-b"])
        .arg(&batch)
        .args(["-P", "2202", "-i"])
        .arg(keys_dir().join("bob"))
        .arg("-o")
        .arg(format!("UserKnownHostsFile={}", kh_file.display()))
        .arg("bob@127.0.0.1")
        .status()
        .unwrap();
    assert!(st.success());
    let openssh_secs = start.elapsed().as_secs_f64();
    let mb = size as f64 / 1048576.0;
    eprintln!(
        "SFTP upload 256 MiB: russh {:.0} MiB/s, OpenSSH {:.0} MiB/s, ratio {:.0} %",
        mb / russh_secs,
        mb / openssh_secs,
        100.0 * openssh_secs / russh_secs
    );
}

// ----- Phase 4: interactive shell ---------------------------------------

use sshm_ssh::shell::{ShellEvent, ShellReader, ShellSpec};

/// Reads output until `needle` appears (or panics after the timeout).
async fn read_until(r: &mut ShellReader, out: &mut Vec<u8>, needle: &str) {
    let fut = async {
        while !String::from_utf8_lossy(out).contains(needle) {
            match r.next().await {
                ShellEvent::Data(d) => out.extend_from_slice(&d),
                other => panic!(
                    "unexpected {other:?}; output so far: {}",
                    String::from_utf8_lossy(out)
                ),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(15), fut)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "timeout waiting for {needle:?}: {}",
                String::from_utf8_lossy(out)
            )
        });
}

async fn bob_session(port: u16, dir: &tempfile::TempDir) -> sshm_ssh::client::SshSession {
    let mut s = spec(port, "bob", &[AuthKind::PublicKey]);
    s.key_path = Some(keys_dir().join("bob"));
    connect(s, kh(dir), TestUi::accepting()).await.unwrap()
}

#[tokio::test]
async fn shell_pty_size_resize_unicode_and_exit() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let sess = bob_session(2201, &dir).await;
    let spec = ShellSpec {
        cols: 100,
        rows: 30,
        env: vec![("LANG".into(), "C.UTF-8".into())],
    };
    let (mut r, w) = sess.open_shell(&spec).await.unwrap();
    let mut out = vec![];
    w.write("echo T=$TERM L=$LANG; stty size; echo MARK$((1))\n".into())
        .await
        .unwrap();
    read_until(&mut r, &mut out, "MARK1\r\n").await;
    let text = String::from_utf8_lossy(&out).to_string();
    assert!(text.contains("T=xterm-256color L=C.UTF-8"), "{text}");
    assert!(text.contains("30 100"), "{text}");

    w.resize(132, 43).await.unwrap();
    out.clear();
    w.write("stty size; echo MARK$((2))\n".into())
        .await
        .unwrap();
    read_until(&mut r, &mut out, "MARK2\r\n").await;
    assert!(String::from_utf8_lossy(&out).contains("43 132"));

    // UTF-8 round trip (emoji, CJK) through the PTY.
    out.clear();
    w.write("printf '%s\\n' 'ñ 漢字 🚀'; echo MARK$((3))\n".into())
        .await
        .unwrap();
    read_until(&mut r, &mut out, "MARK3\r\n").await;
    assert!(String::from_utf8_lossy(&out).contains("ñ 漢字 🚀\r\n"));

    // Ctrl+C reaches the remote process (interrupts sleep).
    out.clear();
    w.write("sleep 30\n".into()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    w.write(vec![3u8].into()).await.unwrap();
    w.write("echo AFTER=$((0+$?))\n".into()).await.unwrap();
    read_until(&mut r, &mut out, "AFTER=130").await;

    w.write("exit 7\n".into()).await.unwrap();
    let mut status = None;
    loop {
        match tokio::time::timeout(Duration::from_secs(10), r.next())
            .await
            .unwrap()
        {
            ShellEvent::Exit(c) => status = Some(c),
            ShellEvent::Closed => break,
            _ => {}
        }
    }
    assert_eq!(status, Some(7));
    assert_eq!(r.next().await, ShellEvent::Closed, "stays closed");
}

#[tokio::test]
async fn several_shells_share_one_session() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let sess = bob_session(2202, &dir).await;
    let spec = ShellSpec {
        cols: 80,
        rows: 24,
        env: vec![],
    };
    let mut shells = vec![];
    for _ in 0..3 {
        shells.push(sess.open_shell(&spec).await.unwrap());
    }
    for (i, (r, w)) in shells.iter_mut().enumerate() {
        let mut out = vec![];
        w.write(format!("echo shell-$((40+{i})) $(cat /etc/sshm-test-name)\n").into())
            .await
            .unwrap();
        read_until(r, &mut out, &format!("shell-{} ubuntu2404", 40 + i)).await;
    }
}

#[tokio::test]
async fn large_output_streams_completely() {
    require_servers!();
    let dir = tempfile::tempdir().unwrap();
    let sess = bob_session(2201, &dir).await;
    let (mut r, w) = sess
        .open_shell(&ShellSpec {
            cols: 80,
            rows: 24,
            env: vec![],
        })
        .await
        .unwrap();
    // 50 MB through the PTY, then exit: measures throughput.
    w.write("stty -echo; head -c 50000000 /dev/zero | tr '\\0' 'x' | fold -w 79; exit\n".into())
        .await
        .unwrap();
    let start = Instant::now();
    let mut total = 0usize;
    loop {
        match tokio::time::timeout(Duration::from_secs(60), r.next())
            .await
            .unwrap()
        {
            ShellEvent::Data(d) => total += d.len(),
            ShellEvent::Closed => break,
            _ => {}
        }
    }
    let secs = start.elapsed().as_secs_f64();
    eprintln!(
        "received {total} bytes in {secs:.2}s ({:.1} MB/s)",
        total as f64 / secs / 1e6
    );
    assert!(total >= 50_000_000, "{total}");
}
