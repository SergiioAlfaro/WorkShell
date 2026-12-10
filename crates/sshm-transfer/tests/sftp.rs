//! Phase 5a acceptance tests against real OpenSSH servers
//! (`scripts/test-servers.sh up`, `SSHM_TEST_SSH=1`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use sshm_ssh::client::{
    AuthKind, BoxFuture as SshFuture, ConnectSpec, CredentialPrompt, HostKeyDecision,
    HostKeyPrompt, Interaction, SshSession, Step, StepStatus, connect,
};
use sshm_ssh::known_hosts::KnownHosts;
use sshm_transfer::engine::{self, BoxFuture, ConflictResolver, Job, Progress};
use sshm_transfer::model::{Conflict, ConflictDecision, Direction, EntryKind, ItemStatus};
use sshm_transfer::{CancellationToken, FsError, RemoteFs};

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

struct Accept;
impl Interaction for Accept {
    fn host_key(&self, _: HostKeyPrompt) -> SshFuture<HostKeyDecision> {
        Box::pin(async { HostKeyDecision::AcceptOnce })
    }
    fn credential(&self, _: CredentialPrompt) -> SshFuture<Option<Vec<secrecy::SecretString>>> {
        Box::pin(async { None })
    }
    fn progress(&self, _: &str, _: Step, _: StepStatus) {}
}

async fn bob(port: u16) -> (SshSession, RemoteFs, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let spec = ConnectSpec {
        label: format!("bob@{port}"),
        host: "127.0.0.1".into(),
        port,
        user: "bob".into(),
        auth_order: vec![AuthKind::PublicKey],
        key_path: Some(keys_dir().join("bob")),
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
    let ssh = connect(spec, kh, Arc::new(Accept)).await.unwrap();
    let fs = RemoteFs::new(ssh.sftp().await.unwrap());
    (ssh, fs, dir)
}

/// Runs a command on the server and returns stdout (test helper only).
async fn exec(ssh: &SshSession, cmd: &str) -> String {
    use russh::ChannelMsg;
    let mut ch = ssh.handle().channel_open_session().await.unwrap();
    ch.exec(true, cmd).await.unwrap();
    let mut out = vec![];
    while let Some(m) = ch.wait().await {
        match m {
            ChannelMsg::Data { data } => out.extend_from_slice(&data),
            ChannelMsg::Close => break,
            _ => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Answers conflicts from a script and records them.
#[derive(Default)]
struct Scripted {
    answers: Mutex<Vec<(ConflictDecision, bool)>>,
    seen: Mutex<Vec<Conflict>>,
}
impl Scripted {
    fn new(answers: &[(ConflictDecision, bool)]) -> Self {
        let s = Self::default();
        *s.answers.lock().unwrap() = answers.iter().rev().copied().collect();
        s
    }
}
impl ConflictResolver for Scripted {
    fn resolve(&self, c: Conflict) -> BoxFuture<(ConflictDecision, bool)> {
        self.seen.lock().unwrap().push(c);
        let a = self
            .answers
            .lock()
            .unwrap()
            .pop()
            .expect("unexpected conflict");
        Box::pin(async move { a })
    }
}

fn sha_file(p: &Path) -> String {
    use std::io::Read;
    let mut f = std::fs::File::open(p).unwrap();
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// relative path → hash (files) or "dir".
fn tree_hashes(root: &Path) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for e in walkdir::WalkDir::new(root).min_depth(1) {
        let e = e.unwrap();
        let rel = e
            .path()
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let v = if e.file_type().is_dir() {
            "dir".to_owned()
        } else {
            sha_file(e.path())
        };
        m.insert(rel, v);
    }
    m
}

const SPECIAL: &[&str] = &[
    "with space.txt",
    "ñandú café.txt",
    "漢字テスト.md",
    "emoji 🚀✨.bin",
    "quote's \"double\".txt",
    "$dollar & amp; semi*star?q.txt",
    "#hash !bang (paren) [br] {brace}.txt",
    "back\\slash.txt",
    "-leading-dash",
    ".hidden",
    "tab\there.txt",
    "trailing space ",
];

/// 1 000 files: special names, empty files, nested folders.
fn make_tree(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    for (i, name) in SPECIAL.iter().enumerate() {
        std::fs::write(root.join(name), format!("content {i} {name}")).unwrap();
    }
    let mut n = SPECIAL.len();
    let mut seed = 0x9e3779b97f4a7c15u64;
    for d in 0..20 {
        let dir = root
            .join(format!("dir {d:02} ñ"))
            .join(format!("sub {}", d % 3));
        std::fs::create_dir_all(&dir).unwrap();
        while n < 1000 && n < SPECIAL.len() + (d + 1) * 50 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let len = if n.is_multiple_of(10) {
                0
            } else {
                (seed % 20_000) as usize
            };
            let data: Vec<u8> = (0..len)
                .map(|k| (seed.wrapping_add(k as u64) % 251) as u8)
                .collect();
            std::fs::write(dir.join(format!("file {n:04} é.dat")), data).unwrap();
            n += 1;
        }
    }
    std::fs::create_dir_all(root.join("empty dir")).unwrap();
    assert_eq!(
        walkdir::WalkDir::new(root)
            .into_iter()
            .filter(|e| e.as_ref().unwrap().file_type().is_file())
            .count(),
        1000
    );
}

async fn run(
    fs: &RemoteFs,
    dir: Direction,
    sources: Vec<String>,
    dest: &str,
    r: &dyn ConflictResolver,
) -> Vec<sshm_transfer::model::ItemResult> {
    let job = Job {
        direction: dir,
        sources,
        destination: dest.into(),
        only: None,
        skip: None,
    };
    engine::run(&job, fs, r, &Progress::default(), &CancellationToken::new())
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn browse_mkdir_rename_delete_without_following_links() {
    require_servers!();
    let (ssh, fs, _d) = bob(2201).await;
    let home = fs.home().await.unwrap();
    assert_eq!(home, "/home/bob");
    let base = fs.mkdir(&home, "browse ñ test").await.unwrap();
    assert_eq!(
        fs.mkdir(&home, "browse ñ test").await.unwrap_err(),
        FsError::AlreadyExists
    );
    let sub = fs.mkdir(&base, "sub").await.unwrap();
    exec(
        &ssh,
        &format!("cd '{base}' && echo hi > sub/f.txt && ln -s /etc etc-link && ln -s sub sub-link"),
    )
    .await;
    let l = fs.list(&base).await.unwrap();
    let get = |n: &str| l.entries.iter().find(|e| e.name == n).unwrap().clone();
    assert_eq!(get("sub").kind, EntryKind::Dir);
    assert_eq!(get("etc-link").kind, EntryKind::Symlink);
    assert_eq!(get("etc-link").target_kind, Some(EntryKind::Dir));
    assert!(l.entries.iter().all(|e| e.name != "." && e.name != ".."));

    let renamed = fs.rename(&sub, "sub 2").await.unwrap();
    assert_eq!(
        fs.rename(&renamed, "etc-link").await.unwrap_err(),
        FsError::AlreadyExists
    );
    assert_eq!(
        fs.list(&format!("{base}/nope")).await.unwrap_err(),
        FsError::NotFound
    );
    assert_eq!(
        fs.list("/root").await.unwrap_err(),
        FsError::PermissionDenied
    );

    // Recursive delete removes the links, never what they point to.
    fs.delete(std::slice::from_ref(&base)).await.unwrap();
    assert!(!fs.exists(&base).await.unwrap());
    assert!(fs.exists("/etc/passwd").await.unwrap());
    assert_eq!(
        fs.delete(&["/".into()]).await.unwrap_err(),
        FsError::Protected
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn tree_of_1000_files_round_trip_and_conflicts() {
    require_servers!();
    let (ssh, fs, _d) = bob(2202).await;
    let local = tempfile::tempdir().unwrap();
    let src = local.path().join("tree ✓");
    make_tree(&src);
    let home = fs.home().await.unwrap();
    let remote_dir = fs.mkdir(&home, "upload-test").await.unwrap();

    let t = Instant::now();
    let r = run(
        &fs,
        Direction::Upload,
        vec![src.to_str().unwrap().into()],
        &remote_dir,
        &Scripted::default(),
    )
    .await;
    let done = r.iter().filter(|i| i.status == ItemStatus::Done).count();
    assert_eq!(
        done,
        1000,
        "{:?}",
        r.iter()
            .filter(|i| i.status != ItemStatus::Done)
            .collect::<Vec<_>>()
    );
    eprintln!("upload of 1000 files: {:.1}s", t.elapsed().as_secs_f64());
    let count = exec(&ssh, &format!("find '{remote_dir}/tree ✓' -type f | wc -l")).await;
    assert_eq!(count.trim(), "1000");
    let tmp_left = exec(
        &ssh,
        &format!("find '{remote_dir}' -name '*.sshm-*.part' | wc -l"),
    )
    .await;
    assert_eq!(tmp_left.trim(), "0");

    let back = local.path().join("back");
    std::fs::create_dir(&back).unwrap();
    let r = run(
        &fs,
        Direction::Download,
        vec![format!("{remote_dir}/tree ✓")],
        back.to_str().unwrap(),
        &Scripted::default(),
    )
    .await;
    assert_eq!(
        r.iter().filter(|i| i.status == ItemStatus::Done).count(),
        1000
    );
    assert_eq!(
        tree_hashes(&src),
        tree_hashes(&back.join("tree ✓")),
        "identical hashes after the round trip"
    );

    // Conflicts: skip everything with «apply to all».
    let modified = src.join("with space.txt");
    std::fs::write(&modified, "changed locally").unwrap();
    let s = Scripted::new(&[(ConflictDecision::Skip, true)]);
    let r = run(
        &fs,
        Direction::Upload,
        vec![src.to_str().unwrap().into()],
        &remote_dir,
        &s,
    )
    .await;
    assert_eq!(s.seen.lock().unwrap().len(), 1, "asked once");
    assert_eq!(s.seen.lock().unwrap()[0].remaining, 999);
    assert_eq!(
        r.iter().filter(|i| i.status == ItemStatus::Skipped).count(),
        1000
    );
    let remote_txt = exec(&ssh, &format!("cat '{remote_dir}/tree ✓/with space.txt'")).await;
    assert!(
        remote_txt.starts_with("content "),
        "never overwritten without a decision"
    );

    // Overwrite one, rename one, skip the rest.
    let s = Scripted::new(&[
        (ConflictDecision::Overwrite, false),
        (ConflictDecision::Rename, false),
        (ConflictDecision::Skip, true),
    ]);
    let r = run(
        &fs,
        Direction::Upload,
        vec![
            src.join("with space.txt").to_str().unwrap().into(),
            src.join("ñandú café.txt").to_str().unwrap().into(),
            src.join(".hidden").to_str().unwrap().into(),
        ],
        &format!("{remote_dir}/tree ✓"),
        &s,
    )
    .await;
    assert_eq!(
        s.seen.lock().unwrap()[1].suggested_name,
        "ñandú café (1).txt"
    );
    assert_eq!(
        r.iter().map(|i| i.status).collect::<Vec<_>>(),
        [ItemStatus::Done, ItemStatus::Done, ItemStatus::Skipped]
    );
    assert_eq!(
        exec(&ssh, &format!("cat '{remote_dir}/tree ✓/with space.txt'")).await,
        "changed locally"
    );
    assert!(
        fs.exists(&format!("{remote_dir}/tree ✓/ñandú café (1).txt"))
            .await
            .unwrap()
    );

    // Folder against an existing file: no overwrite offered; rename works.
    exec(&ssh, &format!("touch '{remote_dir}/clash'")).await;
    let clash = local.path().join("clash");
    std::fs::create_dir(&clash).unwrap();
    std::fs::write(clash.join("in.txt"), "x").unwrap();
    let s = Scripted::new(&[(ConflictDecision::Rename, false)]);
    run(
        &fs,
        Direction::Upload,
        vec![clash.to_str().unwrap().into()],
        &remote_dir,
        &s,
    )
    .await;
    assert!(!s.seen.lock().unwrap()[0].can_overwrite);
    assert!(
        fs.exists(&format!("{remote_dir}/clash (1)/in.txt"))
            .await
            .unwrap()
    );

    // Retry only some items: the rest is not touched (no conflicts asked).
    let only = ["tree ✓/dir 03 ñ/sub 0/file 0170 é.dat".to_owned()]
        .into_iter()
        .collect();
    exec(
        &ssh,
        &format!("rm '{remote_dir}/tree ✓/dir 03 ñ/sub 0/file 0170 é.dat'"),
    )
    .await;
    let job = Job {
        direction: Direction::Upload,
        sources: vec![src.to_str().unwrap().into()],
        destination: remote_dir.clone(),
        only: Some(only),
        skip: None,
    };
    let r = engine::run(
        &job,
        &fs,
        &Scripted::default(),
        &Progress::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(r[0].status, ItemStatus::Done);

    fs.delete(&[remote_dir]).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_symlinks_are_not_followed_and_are_reported() {
    require_servers!();
    let (ssh, fs, _d) = bob(2201).await;
    let home = fs.home().await.unwrap();
    let dir = fs.mkdir(&home, "links-test").await.unwrap();
    exec(&ssh, &format!("cd '{dir}' && echo data > real.txt && ln -s /etc/passwd passwd-link && ln -s /etc etc-dir && mkdir d && ln -s .. d/up")).await;
    let local = tempfile::tempdir().unwrap();
    let r = run(
        &fs,
        Direction::Download,
        vec![dir.clone()],
        local.path().to_str().unwrap(),
        &Scripted::default(),
    )
    .await;
    let excluded: Vec<_> = r
        .iter()
        .filter(|i| i.status == ItemStatus::Excluded)
        .map(|i| (i.relative.as_str(), i.reason.as_deref()))
        .collect();
    assert_eq!(excluded.len(), 3, "{excluded:?}");
    assert!(excluded.iter().all(|(_, why)| *why == Some("symlink")));
    let got = local.path().join("links-test");
    assert!(got.join("real.txt").exists());
    assert!(
        !got.join("passwd-link").exists()
            && !got.join("etc-dir").exists()
            && !got.join("d/up").exists()
    );
    fs.delete(&[dir]).await.unwrap();
}

struct CancelAfter;
impl ConflictResolver for CancelAfter {
    fn resolve(&self, _: Conflict) -> BoxFuture<(ConflictDecision, bool)> {
        Box::pin(async { (ConflictDecision::Cancel, false) })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_leaves_no_partial_file_under_the_final_name() {
    require_servers!();
    let (ssh, fs, _d) = bob(2201).await;
    let home = fs.home().await.unwrap();
    let local = tempfile::tempdir().unwrap();
    let big = local.path().join("big.bin");
    std::fs::write(&big, vec![7u8; 300 * 1024 * 1024]).unwrap();
    for direction in [Direction::Upload, Direction::Download] {
        let (sources, dest) = match direction {
            Direction::Upload => (vec![big.to_str().unwrap().to_owned()], home.clone()),
            Direction::Download => (
                vec![format!("{home}/big.bin")],
                local.path().join("dl").to_str().unwrap().to_owned(),
            ),
        };
        if direction == Direction::Download {
            exec(
                &ssh,
                &format!("head -c 314572800 /dev/zero > {home}/big.bin"),
            )
            .await;
            std::fs::create_dir(local.path().join("dl")).unwrap();
        }
        let cancel = CancellationToken::new();
        let progress = Arc::new(Progress::default());
        let c2 = cancel.clone();
        let p2 = progress.clone();
        let watcher = tokio::spawn(async move {
            while p2.done_bytes.load(std::sync::atomic::Ordering::Relaxed) < 20 * 1024 * 1024 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            c2.cancel();
        });
        let job = Job {
            direction,
            sources,
            destination: dest.clone(),
            only: None,
            skip: None,
        };
        let r = engine::run(&job, &fs, &CancelAfter, &progress, &cancel)
            .await
            .unwrap();
        watcher.await.unwrap();
        assert_eq!(r[0].status, ItemStatus::Cancelled, "{direction:?}");
        match direction {
            Direction::Upload => {
                if fs.exists(&format!("{home}/big.bin")).await.unwrap() {
                    panic!("partial upload under the final name");
                }
                let left = exec(&ssh, &format!("ls -a {home} | grep -c sshm- || true")).await;
                assert_eq!(left.trim(), "0", "temporary file removed");
            }
            Direction::Download => {
                let names: Vec<_> = std::fs::read_dir(&dest)
                    .unwrap()
                    .map(|e| e.unwrap().file_name())
                    .collect();
                assert!(names.is_empty(), "{names:?}");
            }
        }
    }
    exec(&ssh, &format!("rm -f {home}/big.bin")).await;
}

/// 2 GiB file, both directions, hashes checked on both sides. Slow: run
/// with `--ignored`.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn two_gib_file_and_speed_against_openssh() {
    require_servers!();
    let (ssh, fs, _d) = bob(2201).await;
    let home = fs.home().await.unwrap();
    let local =
        tempfile::tempdir_in(std::env::var("SSHM_BIG_DIR").unwrap_or_else(|_| "/tmp".into()))
            .unwrap();
    let big = local.path().join("two gib ñ.bin");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&big).unwrap();
        let mut block = vec![0u8; 1 << 20];
        let mut x = 0x2545F4914F6CDD1Du64;
        for _ in 0..2048 {
            for b in block.chunks_mut(8) {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                b.copy_from_slice(&x.to_le_bytes()[..b.len()]);
            }
            f.write_all(&block).unwrap();
        }
    }
    let local_hash = sha_file(&big);

    let t = Instant::now();
    let r = run(
        &fs,
        Direction::Upload,
        vec![big.to_str().unwrap().into()],
        &home,
        &Scripted::default(),
    )
    .await;
    let up = t.elapsed().as_secs_f64();
    assert_eq!(r[0].status, ItemStatus::Done);
    let remote_hash = exec(&ssh, &format!("sha256sum '{home}/two gib ñ.bin'")).await;
    assert_eq!(
        remote_hash.split_whitespace().next().unwrap(),
        local_hash,
        "remote hash"
    );

    let dl = local.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let t = Instant::now();
    let r = run(
        &fs,
        Direction::Download,
        vec![format!("{home}/two gib ñ.bin")],
        dl.to_str().unwrap(),
        &Scripted::default(),
    )
    .await;
    let down = t.elapsed().as_secs_f64();
    assert_eq!(r[0].status, ItemStatus::Done);
    assert_eq!(
        sha_file(&dl.join("two gib ñ.bin")),
        local_hash,
        "downloaded hash"
    );
    let mb = 2048.0;
    eprintln!(
        "WorkShell: upload {:.1} MiB/s, download {:.1} MiB/s",
        mb / up,
        mb / down
    );

    // Reference: OpenSSH sftp with the same file, key and server.
    let key = keys_dir().join("bob");
    let batch = local.path().join("batch");
    std::fs::write(
        &batch,
        format!(
            "put \"{}\" ref.bin\nget ref.bin \"{}/ref.bin\"\n",
            big.display(),
            dl.display()
        ),
    )
    .unwrap();
    let sftp = |b: &Path| {
        std::process::Command::new("sftp")
            .args([
                "-q",
                "-o",
                "StrictHostKeyChecking=no",
                "-o",
                "UserKnownHostsFile=/dev/null",
                "-o",
                "BatchMode=yes",
                "-i",
            ])
            .arg(&key)
            .args(["-P", "2201", "-b"])
            .arg(b)
            .arg("bob@127.0.0.1")
            .status()
            .unwrap()
    };
    std::fs::write(&batch, format!("put \"{}\" ref.bin\n", big.display())).unwrap();
    let t = Instant::now();
    assert!(sftp(&batch).success());
    let ref_up = t.elapsed().as_secs_f64();
    std::fs::write(
        &batch,
        format!("get ref.bin \"{}/ref.bin\"\n", dl.display()),
    )
    .unwrap();
    let t = Instant::now();
    assert!(sftp(&batch).success());
    let ref_down = t.elapsed().as_secs_f64();
    eprintln!(
        "OpenSSH sftp: upload {:.1} MiB/s, download {:.1} MiB/s",
        mb / ref_up,
        mb / ref_down
    );
    eprintln!(
        "ratio: upload {:.0} %, download {:.0} %",
        100.0 * ref_up / up,
        100.0 * ref_down / down
    );
    assert!(
        ref_up / up >= 0.7 && ref_down / down >= 0.7,
        "≥ 70 % of OpenSSH"
    );
    exec(
        &ssh,
        &format!("rm -f '{home}/two gib ñ.bin' {home}/ref.bin"),
    )
    .await;
}

// ----- Phase 5b: SCP ----------------------------------------------------------

async fn scp_run(
    ssh: &SshSession,
    dir: Direction,
    sources: Vec<String>,
    dest: &str,
    r: &dyn ConflictResolver,
) -> Result<Vec<sshm_transfer::model::ItemResult>, FsError> {
    let job = Job {
        direction: dir,
        sources,
        destination: dest.into(),
        only: None,
        skip: None,
    };
    sshm_transfer::scp::run(
        &job,
        ssh,
        r,
        &Progress::default(),
        &CancellationToken::new(),
    )
    .await
}

async fn bob_ssh(port: u16) -> (SshSession, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let spec = ConnectSpec {
        label: format!("bob@{port}"),
        host: "127.0.0.1".into(),
        port,
        user: "bob".into(),
        auth_order: vec![AuthKind::PublicKey],
        key_path: Some(keys_dir().join("bob")),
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

#[tokio::test(flavor = "multi_thread")]
async fn scp_round_trip_without_sftp_and_conflicts() {
    require_servers!();
    // Port 2203: the SFTP subsystem is disabled.
    let (ssh, _d) = bob_ssh(2203).await;
    assert!(ssh.sftp().await.is_err(), "no SFTP on this server");
    let home = sshm_transfer::scp::remote_home(&ssh).await.unwrap();
    assert_eq!(home, "/home/bob");
    exec(&ssh, "rm -rf scp-test && mkdir scp-test").await;
    let dest = format!("{home}/scp-test");
    let local = tempfile::tempdir().unwrap();
    let src = local.path().join("tree ✓");
    make_tree(&src);
    let big = local.path().join("medium ñ.bin");
    std::fs::write(
        &big,
        (0..20_000_000u32)
            .map(|i| (i % 251) as u8)
            .collect::<Vec<_>>(),
    )
    .unwrap();

    let r = scp_run(
        &ssh,
        Direction::Upload,
        vec![src.to_str().unwrap().into(), big.to_str().unwrap().into()],
        &dest,
        &Scripted::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        r.iter().filter(|i| i.status == ItemStatus::Done).count(),
        1001,
        "{:?}",
        r.iter()
            .filter(|i| i.status != ItemStatus::Done)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        exec(&ssh, "find 'scp-test/tree ✓' -type f | wc -l")
            .await
            .trim(),
        "1000"
    );
    assert_eq!(
        exec(&ssh, "ls -A scp-test | grep -c sshm- || true")
            .await
            .trim(),
        "0",
        "no temporary left"
    );

    let back = tempfile::tempdir().unwrap();
    let r = scp_run(
        &ssh,
        Direction::Download,
        vec![format!("{dest}/tree ✓"), format!("{dest}/medium ñ.bin")],
        back.path().to_str().unwrap(),
        &Scripted::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        r.iter().filter(|i| i.status == ItemStatus::Done).count(),
        1001
    );
    assert_eq!(
        tree_hashes(&src),
        tree_hashes(&back.path().join("tree ✓")),
        "identical hashes (tree)"
    );
    assert_eq!(
        sha_file(&big),
        sha_file(&back.path().join("medium ñ.bin")),
        "identical hash (20 MB file)"
    );
    let remote_sha = exec(&ssh, "sha256sum 'scp-test/medium ñ.bin'").await;
    assert_eq!(
        remote_sha.split_whitespace().next().unwrap(),
        sha_file(&big)
    );

    // Conflicts per top-level item: skip, then rename, then replace (merge).
    std::fs::write(src.join("with space.txt"), "changed").unwrap();
    let s = Scripted::new(&[
        (ConflictDecision::Skip, false),
        (ConflictDecision::Rename, false),
    ]);
    let r = scp_run(
        &ssh,
        Direction::Upload,
        vec![src.to_str().unwrap().into(), big.to_str().unwrap().into()],
        &dest,
        &s,
    )
    .await
    .unwrap();
    assert_eq!(s.seen.lock().unwrap().len(), 2);
    assert_eq!(s.seen.lock().unwrap()[0].remaining, 1);
    assert!(r.iter().any(|i| i.status == ItemStatus::Skipped));
    assert!(exec(&ssh, "ls scp-test").await.contains("medium ñ (1).bin"));
    let s = Scripted::new(&[(ConflictDecision::Overwrite, false)]);
    scp_run(
        &ssh,
        Direction::Upload,
        vec![src.to_str().unwrap().into()],
        &dest,
        &s,
    )
    .await
    .unwrap();
    assert_eq!(
        exec(&ssh, "cat 'scp-test/tree ✓/with space.txt'").await,
        "changed",
        "folder merged, file replaced"
    );
    assert_eq!(
        exec(&ssh, "find 'scp-test/tree ✓' -type f | wc -l")
            .await
            .trim(),
        "1000"
    );

    // Download conflict: rename keeps both locally.
    let s = Scripted::new(&[(ConflictDecision::Rename, false)]);
    scp_run(
        &ssh,
        Direction::Download,
        vec![format!("{dest}/medium ñ.bin")],
        back.path().to_str().unwrap(),
        &s,
    )
    .await
    .unwrap();
    assert!(back.path().join("medium ñ (1).bin").exists());

    // Missing remote file: clear per-item failure, nothing written.
    let r = scp_run(
        &ssh,
        Direction::Download,
        vec![format!("{dest}/missing.txt")],
        back.path().to_str().unwrap(),
        &Scripted::default(),
    )
    .await
    .unwrap();
    assert_eq!(r[0].status, ItemStatus::Failed);
    assert_eq!(r[0].reason.as_deref(), Some("FS_NOT_FOUND"));
    assert!(
        std::fs::read_dir(back.path()).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("sshm-"))
    );
    exec(&ssh, "rm -rf scp-test").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scp_unavailable_is_a_clear_error() {
    require_servers!();
    // Port 2204: no scp binary on the server.
    let (ssh, _d) = bob_ssh(2204).await;
    let local = tempfile::tempdir().unwrap();
    std::fs::write(local.path().join("x"), "x").unwrap();
    let t = Instant::now();
    let e = scp_run(
        &ssh,
        Direction::Upload,
        vec![local.path().join("x").to_str().unwrap().into()],
        "/tmp",
        &Scripted::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(e, FsError::ScpUnavailable);
    assert!(t.elapsed() < Duration::from_secs(5), "no hang");
}

#[tokio::test(flavor = "multi_thread")]
async fn scp_cancel_leaves_nothing() {
    require_servers!();
    let (ssh, _d) = bob_ssh(2203).await;
    let local = tempfile::tempdir().unwrap();
    let big = local.path().join("big.bin");
    std::fs::write(&big, vec![3u8; 200 * 1024 * 1024]).unwrap();
    let cancel = CancellationToken::new();
    let progress = Arc::new(Progress::default());
    let (c2, p2) = (cancel.clone(), progress.clone());
    tokio::spawn(async move {
        while p2.done_bytes.load(std::sync::atomic::Ordering::Relaxed) < 10 * 1024 * 1024 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        c2.cancel();
    });
    let job = Job {
        direction: Direction::Upload,
        sources: vec![big.to_str().unwrap().into()],
        destination: "/home/bob".into(),
        only: None,
        skip: None,
    };
    let r = sshm_transfer::scp::run(&job, &ssh, &Scripted::default(), &progress, &cancel)
        .await
        .unwrap();
    assert_eq!(r[0].status, ItemStatus::Cancelled);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        exec(
            &ssh,
            "ls -A /home/bob | grep -c -e big.bin -e sshm- || true"
        )
        .await
        .trim(),
        "0"
    );
}
