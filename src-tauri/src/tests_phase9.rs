//! Phase 9: port knocking and bulk operations.
//!
//! Tests named `ssh_*` need the OpenSSH test servers (`SSHM_TEST_SSH=1`,
//! `scripts/test-servers.sh up`). Knocks only ever go to 127.0.0.1 or to
//! the `knock` test container through the local Docker bridge.

use std::sync::Arc;
use std::time::{Duration, Instant};

use sshm_core::activity::{ActivityCategory, ActivityQuery};
use sshm_core::error::ErrorCode;
use sshm_core::model::{KnockProtocol, KnockStep, PortKnocking, SecretUpdate, TransferProtocol};
use sshm_ssh::client::HostKeyDecision;

use crate::model::{
    BulkCommandInput, BulkDownloadInput, BulkItemState, BulkKind, BulkRun, BulkUploadInput,
    ConflictPolicy, KnockTestInput, KnockTestResult, SessionState, TransferState,
};
use crate::state::AppState;
use crate::tests_phase3::{Events, auto_answer, group, input, ssh_enabled, unlocked, wait_state};

/// Last session event for `session` once it reaches `state` (with error).
async fn wait_json(events: &Events, session: &str, state: &str) -> serde_json::Value {
    for _ in 0..600 {
        let last = events
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(n, v)| n == crate::model::SESSION_EVENT && v["id"] == session)
            .map(|(_, v)| v.clone());
        if let Some(v) = last
            && v["state"] == state
        {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("session {session} never reached {state}");
}
use crate::tests_phase6::{command_count, enable_commands};

const ALICE_PW: &str = "alice-test-password";

fn knocking(steps: &[(u16, KnockProtocol)]) -> PortKnocking {
    PortKnocking {
        enabled: true,
        steps: steps
            .iter()
            .map(|&(port, protocol)| KnockStep { port, protocol })
            .collect(),
        delay_ms: 100,
        timeout_ms: 1500,
        retries: 0,
        retry_interval_ms: 200,
    }
}

fn the_sequence() -> PortKnocking {
    knocking(&[
        (7000, KnockProtocol::Tcp),
        (8000, KnockProtocol::Udp),
        (9000, KnockProtocol::Tcp),
    ])
}

/// Tests that use the shared knock server (its firewall state) run one at a
/// time: one test's right sequence or reset must not affect another's.
static KNOCK_SERVER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Waits (up to 10 s) for an activity event: the session's "failed" event is
/// emitted just before the failure is written to the activity log.
async fn wait_activity(
    st: &AppState,
    cats: Vec<ActivityCategory>,
    found: impl Fn(&sshm_core::activity::ActivityEvent) -> bool,
) -> Vec<sshm_core::activity::ActivityEvent> {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let ev = activity(st, cats.clone()).await;
        if ev.iter().any(&found) || Instant::now() > until {
            return ev;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn activity(
    st: &AppState,
    cats: Vec<ActivityCategory>,
) -> Vec<sshm_core::activity::ActivityEvent> {
    st.activity_query(ActivityQuery {
        categories: cats,
        ..Default::default()
    })
    .await
    .unwrap()
    .events
}

// ----- configuration ---------------------------------------------------------

#[tokio::test]
async fn knock_configuration_is_validated_saved_and_kept_out_of_exports() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;

    // Invalid settings are refused field by field.
    let cases: Vec<(PortKnocking, &str)> = vec![
        (knocking(&[]), "knockSteps"),
        (knocking(&[(0, KnockProtocol::Tcp)]), "knockSteps"),
        (knocking(&[(7000, KnockProtocol::Tcp); 17]), "knockSteps"),
        (
            PortKnocking {
                delay_ms: 10_001,
                ..the_sequence()
            },
            "knockDelayMs",
        ),
        (
            PortKnocking {
                timeout_ms: 100,
                ..the_sequence()
            },
            "knockTimeoutMs",
        ),
        (
            PortKnocking {
                retries: 11,
                ..the_sequence()
            },
            "knockRetries",
        ),
        (
            PortKnocking {
                retry_interval_ms: 60_001,
                ..the_sequence()
            },
            "knockRetryIntervalMs",
        ),
    ];
    for (k, field) in cases {
        let mut i = input("k", "127.0.0.1", 22, "alice");
        i.port_knocking = Some(k);
        let err = st.connection_save(None, i).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(err.details.unwrap()["field"], field);
    }

    // Saved and read back; disabled knocking keeps its sequence for later.
    let mut i = input("knocked", "127.0.0.1", 2222, "alice");
    i.port_knocking = Some(the_sequence());
    let c = st.connection_save(None, i.clone()).await.unwrap();
    assert_eq!(
        st.connection_get(&c.id).await.unwrap().port_knocking,
        Some(the_sequence())
    );
    i.port_knocking = Some(PortKnocking {
        enabled: false,
        ..the_sequence()
    });
    let c = st.connection_save(Some(c.id), i).await.unwrap();
    let back = st
        .connection_get(&c.id)
        .await
        .unwrap()
        .port_knocking
        .unwrap();
    assert!(!back.enabled);
    assert_eq!(back.steps.len(), 3);

    // Knocking needs a direct connection (knocks leave from this computer).
    let jump = st
        .connection_save(None, input("bastion", "127.0.0.1", 2205, "alice"))
        .await
        .unwrap();
    let mut behind = input("behind", "internal", 22, "alice");
    behind.jump_connection_id = Some(jump.id.clone());
    behind.port_knocking = Some(the_sequence());
    let err = st.connection_save(None, behind).await.unwrap_err();
    assert_eq!(err.details.unwrap()["field"], "knockSteps");

    // Exports never carry the sequence.
    let out = dir.path().join("export.json");
    st.connections_export_to(out.clone()).await.unwrap();
    let text = std::fs::read_to_string(out).unwrap();
    assert!(!text.contains("7000") && !text.contains("9000"), "{text}");
}

#[tokio::test]
async fn servers_without_knocking_connect_exactly_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    let plain = st
        .connection_save(None, input("plain", "127.0.0.1", 2201, "alice"))
        .await
        .unwrap();
    let h = st.require_unlocked().await.unwrap();
    let (spec, _) = st.build_spec(&h, &plain.id).await.unwrap();
    assert!(spec.knock.is_none());

    // A disabled configuration does not knock either.
    let mut off = input("off", "127.0.0.1", 2201, "alice");
    off.port_knocking = Some(PortKnocking {
        enabled: false,
        ..the_sequence()
    });
    let off = st.connection_save(None, off).await.unwrap();
    let (spec, _) = st.build_spec(&h, &off.id).await.unwrap();
    assert!(spec.knock.is_none());

    // A jump host's own knocking applies to its (direct) hop only.
    let mut bastion = input("bastion", "127.0.0.1", 2205, "alice");
    bastion.port_knocking = Some(the_sequence());
    let bastion = st.connection_save(None, bastion).await.unwrap();
    let mut behind = input("behind", "internal", 22, "alice");
    behind.jump_connection_id = Some(bastion.id);
    let behind = st.connection_save(None, behind).await.unwrap();
    let (spec, _) = st.build_spec(&h, &behind.id).await.unwrap();
    assert!(spec.knock.is_none());
    let hop = spec.jump.unwrap();
    assert_eq!(hop.knock.as_ref().unwrap().steps.len(), 3);
    assert_eq!(hop.knock.as_ref().unwrap().attempts(), 1);
}

/// Manual test against local sockets only: knocks to closed 127.0.0.1
/// ports, then the «SSH» port is a local listener.
#[tokio::test]
async fn knock_test_reports_open_closed_and_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let open_port = listener.local_addr().unwrap().port();
    let closed_port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let seq = knocking(&[
        (closed_port, KnockProtocol::Tcp),
        (closed_port, KnockProtocol::Udp),
    ]);
    let report = st
        .knock_test(
            "t1",
            KnockTestInput {
                host: "127.0.0.1".into(),
                port: open_port,
                knocking: seq.clone(),
                connection_label: Some("local".into()),
            },
        )
        .await
        .unwrap();
    assert_eq!(report.result, KnockTestResult::PortOpen);
    assert_eq!(report.attempts, 1);
    // Progress shows the attempt, never a port.
    let progress: Vec<serde_json::Value> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, v)| n == crate::model::PROGRESS_EVENT && v["attemptId"] == "t1")
        .map(|(_, v)| v.clone())
        .collect();
    assert_eq!(progress[0]["attempt"], serde_json::json!([1, 1]));
    assert!(!progress[0].to_string().contains(&closed_port.to_string()));

    // Closed after every attempt: retries are counted.
    let report = st
        .knock_test(
            "t2",
            KnockTestInput {
                host: "127.0.0.1".into(),
                port: closed_port,
                knocking: PortKnocking {
                    retries: 1,
                    timeout_ms: 500,
                    retry_interval_ms: 0,
                    ..seq.clone()
                },
                connection_label: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(report.result, KnockTestResult::PortClosed);
    assert_eq!(report.attempts, 2);

    // Cancelled while waiting for the port.
    let st2 = st.clone();
    let slow = PortKnocking {
        timeout_ms: 60_000,
        retries: 10,
        ..seq
    };
    let task = tokio::spawn(async move {
        st2.knock_test(
            "t3",
            KnockTestInput {
                host: "127.0.0.1".into(),
                port: closed_port,
                knocking: slow,
                connection_label: None,
            },
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(400)).await;
    let started = Instant::now();
    st.knock_test_cancel("t3").await.unwrap();
    let report = task.await.unwrap().unwrap();
    assert_eq!(report.result, KnockTestResult::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(2));

    // The activity log has the result and counts, never the ports.
    let ev = activity(&st, vec![ActivityCategory::Connection]).await;
    let tested: Vec<_> = ev
        .iter()
        .filter(|e| e.action == "port_knock_tested")
        .collect();
    assert_eq!(tested.len(), 3);
    for e in tested {
        let s = serde_json::to_string(e).unwrap();
        assert!(
            !s.contains(&closed_port.to_string()) && !s.contains(&open_port.to_string()),
            "{s}"
        );
    }
    drop(listener);
}

// ----- bulk commands without servers ---------------------------------------------

fn cmd(ids: &[String], command: &str) -> BulkCommandInput {
    BulkCommandInput {
        connection_ids: ids.to_vec(),
        command: command.into(),
        concurrency: 2,
        timeout_secs: 30,
        confirm_count: None,
        retry_of: None,
    }
}

async fn wait_run(st: &AppState, id: &str, secs: u64) -> BulkRun {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        let run = st
            .bulk_runs_list()
            .await
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        let done = match run.kind {
            BulkKind::Command => run.finished_at.is_some(),
            _ => {
                let transfers = st.transfers.list();
                run.items.iter().all(|i| {
                    i.state.is_finished()
                        || (!i.transfer_ids.is_empty()
                            && i.transfer_ids.iter().all(|t| {
                                transfers
                                    .iter()
                                    .any(|x| &x.id == t && x.state.is_finished())
                            }))
                })
            }
        };
        if done {
            return run;
        }
        assert!(
            Instant::now() < deadline,
            "bulk run {id} did not finish: {run:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn bulk_commands_are_validated_and_risky_ones_need_the_typed_count() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    let a = st
        .connection_save(None, input("a", "127.0.0.1", 1, "alice"))
        .await
        .unwrap();
    let b = st
        .connection_save(None, input("b", "127.0.0.1", 1, "alice"))
        .await
        .unwrap();
    let ids = vec![a.id.clone(), b.id.clone()];

    let bad = |e: sshm_core::AppError| e.details.unwrap()["field"].as_str().unwrap().to_owned();
    assert_eq!(
        bad(st.bulk_command_start(cmd(&[], "uptime")).await.unwrap_err()),
        "connectionIds"
    );
    assert_eq!(
        bad(st.bulk_command_start(cmd(&ids, "   ")).await.unwrap_err()),
        "command"
    );
    assert_eq!(
        bad(st
            .bulk_command_start(cmd(&[a.id.clone(), a.id.clone()], "uptime"))
            .await
            .unwrap_err()),
        "connectionIds"
    );
    assert_eq!(
        bad(st
            .bulk_command_start(BulkCommandInput {
                concurrency: 0,
                ..cmd(&ids, "uptime")
            })
            .await
            .unwrap_err()),
        "concurrency"
    );
    assert_eq!(
        bad(st
            .bulk_command_start(BulkCommandInput {
                concurrency: 17,
                ..cmd(&ids, "uptime")
            })
            .await
            .unwrap_err()),
        "concurrency"
    );
    assert_eq!(
        st.bulk_command_start(cmd(&["missing".into()], "uptime"))
            .await
            .unwrap_err()
            .code,
        ErrorCode::ConnectionNotFound
    );
    // Destructive or privileged: the number of servers must be typed.
    for c in ["rm -rf /tmp/x", "sudo systemctl restart nginx"] {
        assert_eq!(
            bad(st.bulk_command_start(cmd(&ids, c)).await.unwrap_err()),
            "confirmCount"
        );
        let wrong = BulkCommandInput {
            confirm_count: Some(1),
            ..cmd(&ids, c)
        };
        assert_eq!(
            bad(st.bulk_command_start(wrong).await.unwrap_err()),
            "confirmCount"
        );
    }
    // A sensitive group or the root user count as risky too.
    let g = st.group_save(None, group("prod", true)).await.unwrap();
    let mut s = input("s", "127.0.0.1", 1, "alice");
    s.group_id = Some(g.id);
    let s = st.connection_save(None, s).await.unwrap();
    let root = st
        .connection_save(None, input("r", "127.0.0.1", 1, "root"))
        .await
        .unwrap();
    for target in [s.id, root.id] {
        let err = st
            .bulk_command_start(cmd(std::slice::from_ref(&target), "uptime"))
            .await
            .unwrap_err();
        assert_eq!(bad(err), "confirmCount");
        let ok = BulkCommandInput {
            confirm_count: Some(1),
            ..cmd(&[target], "uptime")
        };
        let run = st.bulk_command_start(ok).await.unwrap();
        wait_run(&st, &run.id, 30).await;
    }
    // Nothing ran for the refused requests.
    assert_eq!(st.bulk_runs_list().await.unwrap().len(), 2);
}

/// Unreachable servers fail one by one; the run is never «successful».
#[tokio::test]
async fn bulk_command_errors_are_per_server_and_secrets_stay_out_of_history() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    enable_commands(&st, true).await;
    let mut ids = vec![];
    for n in 0..3 {
        let mut i = input(&format!("down{n}"), "127.0.0.1", 1, "alice");
        i.options.connect_timeout_secs = 3;
        ids.push(st.connection_save(None, i).await.unwrap().id);
    }
    let run = st.bulk_command_start(cmd(&ids, "uptime")).await.unwrap();
    assert_eq!(run.items.len(), 3);
    let run = wait_run(&st, &run.id, 30).await;
    for item in &run.items {
        assert_eq!(item.state, BulkItemState::Failed, "{item:?}");
        assert_eq!(
            item.error.as_ref().unwrap().code,
            ErrorCode::SshConnectionRefused
        );
    }
    // The plain command went to the (encrypted) history, once per server.
    assert_eq!(command_count(&st).await, 3);

    // A command that looks like it carries a secret is never recorded.
    let secret = "mysql --password=Sup3rSecret -e 'select 1'";
    let run = st.bulk_command_start(cmd(&ids, secret)).await.unwrap();
    wait_run(&st, &run.id, 30).await;
    assert_eq!(command_count(&st).await, 3);
    // Nor is one starting with a space (shell convention).
    let run = st.bulk_command_start(cmd(&ids, " uptime")).await.unwrap();
    wait_run(&st, &run.id, 30).await;
    assert_eq!(command_count(&st).await, 3);

    // The activity log: counts, never the command or its text.
    let ev = activity(&st, vec![ActivityCategory::BulkOperation]).await;
    assert!(ev.iter().any(|e| e.action == "bulk_command_finished"
        && e.details["failed"] == 3
        && e.outcome == sshm_core::activity::Outcome::Failure));
    let all = serde_json::to_string(&ev).unwrap();
    assert!(!all.contains("Sup3rSecret") && !all.contains("mysql") && !all.contains("uptime"));
    // Nothing on disk either (database and logs).
    for f in walk(dir.path()) {
        let bytes = std::fs::read(&f).unwrap_or_default();
        assert!(
            !bytes.windows(11).any(|w| w == b"Sup3rSecret"),
            "secret found in {}",
            f.display()
        );
    }
}

fn walk(p: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                out.extend(walk(&path));
            } else {
                out.push(path);
            }
        }
    }
    out
}

#[tokio::test]
async fn bulk_cancel_while_connecting_leaves_no_session() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = unlocked(dir.path()).await;
    // A server that never answers keeps the item «connecting».
    let blackhole = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = blackhole.local_addr().unwrap().port();
    let mut i = input("silent", "127.0.0.1", port, "alice");
    i.options.connect_timeout_secs = 60;
    let c = st.connection_save(None, i).await.unwrap();
    let run = st.bulk_command_start(cmd(&[c.id], "uptime")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    st.bulk_cancel(&run.id).await.unwrap();
    let started = Instant::now();
    let run = wait_run(&st, &run.id, 10).await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(run.cancelled);
    assert_eq!(run.items[0].state, BulkItemState::Cancelled);
    // No session is left behind.
    assert!(st.sessions.list().is_empty(), "{:?}", st.sessions.list());
    drop(blackhole);
}

// ----- against the test servers ----------------------------------------------

fn knock_host() -> Option<String> {
    if let Ok(h) = std::env::var("SSHM_TEST_KNOCK_HOST") {
        return Some(h);
    }
    let out = std::process::Command::new("docker")
        .args([
            "inspect",
            "-f",
            "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}",
            "sshm-test-knock-1",
        ])
        .output()
        .ok()?;
    let ip = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    // Only a private Docker bridge address: never anything else.
    (out.status.success() && ip.starts_with("172.")).then_some(ip)
}

/// Closes port 22 again (knockd also does it after 30 s).
fn reset_knock_firewall() {
    let _ = std::process::Command::new("docker")
        .args([
            "exec",
            "sshm-test-knock-1",
            "sh",
            "-c",
            "while iptables -D INPUT -p tcp --dport 22 -s 172.16.0.0/12 -j ACCEPT 2>/dev/null; do :; done; \
             iptables -S INPUT | grep -- '--dport 22 -j ACCEPT' | sed 's/^-A/-D/' | while read r; do iptables $r; done",
        ])
        .status();
}

fn alice(name: &str, host: &str, port: u16) -> sshm_core::model::ConnectionInput {
    let mut i = input(name, host, port, "alice");
    i.password = SecretUpdate::Set(ALICE_PW.into());
    i
}

type KnockWorld = (
    tempfile::TempDir,
    Arc<AppState>,
    Events,
    String,
    tokio::sync::MutexGuard<'static, ()>,
);

async fn knock_world() -> Option<KnockWorld> {
    if !ssh_enabled() {
        return None;
    }
    let host = knock_host()?;
    let guard = KNOCK_SERVER.lock().await;
    reset_knock_firewall();
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    Some((dir, st, events, host, guard))
}

fn steps_of(events: &Events, attempt: &str) -> Vec<(String, String)> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, v)| n == crate::model::PROGRESS_EVENT && v["attemptId"] == attempt)
        .map(|(_, v)| {
            (
                v["step"].as_str().unwrap().to_owned(),
                v["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn ssh_knocking_opens_the_port_and_the_session_connects() {
    let Some((_d, st, events, host, _knock)) = knock_world().await else {
        return;
    };
    let answers = auto_answer(st.clone(), events.clone(), HostKeyDecision::AcceptOnce);

    // Without knocking the port stays closed (filtered): connection fails.
    let mut closed = alice("knock-none", &host, 22);
    closed.options.connect_timeout_secs = 3;
    let closed = st.connection_save(None, closed).await.unwrap();
    let s = st.session_open(&closed.id, false).await.unwrap();
    let v = wait_json(&events, &s.id, "failed").await;
    assert_eq!(v["error"]["code"], "SSH_TIMEOUT");

    // With the right sequence it opens and the session connects.
    let mut k = alice("knock-ok", &host, 22);
    k.port_knocking = Some(the_sequence());
    let k = st.connection_save(None, k).await.unwrap();
    let s = st.session_open(&k.id, false).await.unwrap();
    wait_state(&events, &s.id, &[SessionState::Connected]).await;
    let steps = steps_of(&events, &s.id);
    let knock_at = steps
        .iter()
        .position(|(s, st)| s == "knock" && st == "ok")
        .unwrap();
    let tcp_at = steps.iter().position(|(s, _)| s == "tcp").unwrap();
    assert!(knock_at < tcp_at, "{steps:?}");
    st.session_close(&s.id).await.unwrap();

    let ev = activity(&st, vec![ActivityCategory::Connection]).await;
    let ok = ev
        .iter()
        .find(|e| e.action == "port_knock_succeeded")
        .unwrap();
    assert_eq!(ok.details["steps"], 3);
    assert_eq!(ok.details["attempts"], 1);
    assert_eq!(ok.details["origin"], "connect");
    let s = serde_json::to_string(&ev).unwrap();
    for p in ["7000", "8000", "9000"] {
        assert!(!s.contains(p), "port {p} in the activity log");
    }
    answers.abort();
    reset_knock_firewall();
}

#[tokio::test]
async fn ssh_wrong_sequence_fails_with_retries_and_no_ssh_attempt() {
    let Some((_d, st, events, host, _knock)) = knock_world().await else {
        return;
    };
    let answers = auto_answer(st.clone(), events.clone(), HostKeyDecision::AcceptOnce);
    let mut k = alice("knock-wrong", &host, 22);
    k.port_knocking = Some(PortKnocking {
        retries: 1,
        timeout_ms: 1000,
        retry_interval_ms: 300,
        ..knocking(&[
            (7000, KnockProtocol::Tcp),
            (9000, KnockProtocol::Tcp),
            (8000, KnockProtocol::Udp),
        ])
    });
    let k = st.connection_save(None, k).await.unwrap();
    let started = Instant::now();
    let s = st.session_open(&k.id, false).await.unwrap();
    let v = wait_json(&events, &s.id, "failed").await;
    assert_eq!(v["error"]["code"], "PORT_KNOCK_FAILED");
    assert_eq!(v["error"]["details"]["attempts"], 2);
    // Two attempts of ~1 s plus the pause between them.
    assert!(started.elapsed() >= Duration::from_millis(2000));
    // No SSH step was even started.
    let steps = steps_of(&events, &s.id);
    assert!(
        steps.iter().all(|(s, _)| s == "resolve" || s == "knock"),
        "{steps:?}"
    );
    let ev = wait_activity(&st, vec![ActivityCategory::Connection], |e| {
        e.action == "connect_failed" && e.details["code"] == "PORT_KNOCK_FAILED"
    })
    .await;
    let failed = ev.iter().find(|e| e.action == "port_knock_failed").unwrap();
    assert_eq!(failed.details["attempts"], 2);
    assert!(
        ev.iter()
            .any(|e| e.action == "connect_failed" && e.details["code"] == "PORT_KNOCK_FAILED")
    );

    // The manual test agrees, and the right sequence opens it.
    let report = st
        .knock_test(
            "manual",
            KnockTestInput {
                host: host.clone(),
                port: 22,
                knocking: the_sequence(),
                connection_label: Some("knock".into()),
            },
        )
        .await
        .unwrap();
    assert_eq!(report.result, KnockTestResult::PortOpen);
    answers.abort();
    reset_knock_firewall();
}

/// Bulk commands, connections closing a knocked server included.
#[tokio::test]
async fn ssh_bulk_command_reports_each_server_independently() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), HostKeyDecision::AcceptOnce);
    let mut ids = vec![];
    for (n, port) in [("debian13", 2201), ("ubuntu2404", 2202), ("busybox", 2206)] {
        ids.push(
            st.connection_save(None, alice(n, "127.0.0.1", port))
                .await
                .unwrap()
                .id,
        );
    }
    let mut down = alice("down", "127.0.0.1", 1);
    down.options.connect_timeout_secs = 3;
    ids.push(st.connection_save(None, down).await.unwrap().id);
    // Held until the end of the test: it knocks on the shared knock server.
    let mut _knock = None;
    if let Some(host) = knock_host() {
        _knock = Some(KNOCK_SERVER.lock().await);
        reset_knock_firewall();
        let mut k = alice("knock", &host, 22);
        k.port_knocking = Some(the_sequence());
        ids.push(st.connection_save(None, k).await.unwrap().id);
    }

    let command = "n=$(cat /etc/sshm-test-name); echo \"out:$n\"; echo \"err:$n\" >&2; \
                   [ \"$n\" != busybox ] || exit 7";
    let run = st.bulk_command_start(cmd(&ids, command)).await.unwrap();
    let run = wait_run(&st, &run.id, 90).await;
    for item in &run.items {
        let name = item.label.split(' ').next().unwrap();
        match name {
            "down" => {
                assert_eq!(item.state, BulkItemState::Failed);
                assert!(item.exit_code.is_none());
                assert_eq!(
                    item.error.as_ref().unwrap().code,
                    ErrorCode::SshConnectionRefused
                );
            }
            "busybox" => {
                assert_eq!(item.state, BulkItemState::Failed, "{item:?}");
                assert_eq!(item.exit_code, Some(7));
                assert!(item.error.is_none());
                assert_eq!(item.stdout.trim(), "out:busybox");
                assert_eq!(item.stderr.trim(), "err:busybox");
            }
            n => {
                assert_eq!(item.state, BulkItemState::Completed, "{item:?}");
                assert_eq!(item.exit_code, Some(0));
                assert_eq!(item.stdout.trim(), format!("out:{n}"));
                assert_eq!(item.stderr.trim(), format!("err:{n}"));
                assert!(item.finished_at.unwrap() >= item.started_at.unwrap());
            }
        }
    }
    // Output also arrived live, per stream and server.
    let chunks: Vec<serde_json::Value> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, _)| n == crate::model::BULK_OUTPUT_EVENT)
        .map(|(_, v)| v.clone())
        .collect();
    assert!(
        chunks
            .iter()
            .any(|c| c["stream"] == "stderr" && c["data"] == "err:debian13\n")
    );
    // Sessions opened for the run are closed with it.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(st.sessions.list().is_empty(), "{:?}", st.sessions.list());

    // Retrying the failed servers is a new run with only those.
    let failed: Vec<String> = run
        .items
        .iter()
        .filter(|i| i.state == BulkItemState::Failed)
        .map(|i| i.connection_id.clone())
        .collect();
    assert_eq!(failed.len(), 2);
    let retry = st
        .bulk_command_start(BulkCommandInput {
            retry_of: Some(run.id.clone()),
            ..cmd(&failed, "true")
        })
        .await
        .unwrap();
    let retry = wait_run(&st, &retry.id, 60).await;
    assert_eq!(retry.retry_of.as_deref(), Some(run.id.as_str()));
    assert_eq!(retry.items.len(), 2);
    answers.abort();
    reset_knock_firewall();
}

#[tokio::test]
async fn ssh_bulk_concurrency_cancel_timeout_and_large_output() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), HostKeyDecision::AcceptOnce);
    let mut ids = vec![];
    for (n, port) in [("a", 2201), ("b", 2202), ("c", 2201), ("d", 2202)] {
        ids.push(
            st.connection_save(None, alice(n, "127.0.0.1", port))
                .await
                .unwrap()
                .id,
        );
    }
    // Concurrency 2: never more than two servers running at once.
    let started = Instant::now();
    let run = st
        .bulk_command_start(BulkCommandInput {
            concurrency: 2,
            ..cmd(&ids, "sleep 2")
        })
        .await
        .unwrap();
    let run = wait_run(&st, &run.id, 60).await;
    assert!(
        run.items
            .iter()
            .all(|i| i.state == BulkItemState::Completed)
    );
    assert!(
        started.elapsed() >= Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    let mut max_running = 0;
    for (n, v) in events.lock().unwrap().iter() {
        if n == crate::model::BULK_EVENT && v["id"] == run.id.as_str() {
            let busy = v["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|i| i["state"] == "connecting" || i["state"] == "running")
                .count();
            max_running = max_running.max(busy);
        }
    }
    assert_eq!(max_running, 2);

    // Cancel: the running servers stop, the waiting ones never start.
    let marker = format!("sshm-p9-{}", std::process::id());
    let long = format!("exec -a {marker} sleep 120");
    let run = st
        .bulk_command_start(BulkCommandInput {
            concurrency: 2,
            ..cmd(&ids, &long)
        })
        .await
        .unwrap();
    for _ in 0..100 {
        let r = st
            .bulk_runs_list()
            .await
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap();
        if r.items
            .iter()
            .filter(|i| i.state == BulkItemState::Running)
            .count()
            == 2
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let t = Instant::now();
    st.bulk_cancel(&run.id).await.unwrap();
    let run = wait_run(&st, &run.id, 15).await;
    assert!(t.elapsed() < Duration::from_secs(5));
    assert!(
        run.items
            .iter()
            .all(|i| i.state == BulkItemState::Cancelled),
        "{run:?}"
    );
    assert_eq!(
        run.items.iter().filter(|i| i.started_at.is_some()).count(),
        2
    );
    // What happened to the remote processes is reported, not assumed.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let left = std::process::Command::new("docker")
        .args([
            "exec",
            "sshm-test-debian13-1",
            "sh",
            "-c",
            &format!("ps -eo args= | grep -c '^{marker} 120'"),
        ])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    eprintln!("PHASE9 remote processes left after cancel on debian13: {left}");
    // OpenSSH (9.x on the test servers) honours the TERM signal request.
    // Other servers may not: the guide documents it as a limitation.
    assert_eq!(left, "0");
    let _ = std::process::Command::new("docker")
        .args(["exec", "sshm-test-debian13-1", "pkill", "-f", &marker])
        .status();
    let _ = std::process::Command::new("docker")
        .args(["exec", "sshm-test-ubuntu2404-1", "pkill", "-f", &marker])
        .status();

    // Timeout per server.
    let run = st
        .bulk_command_start(BulkCommandInput {
            timeout_secs: 1,
            ..cmd(&ids[..1], "sleep 5; echo late")
        })
        .await
        .unwrap();
    let run = wait_run(&st, &run.id, 20).await;
    let item = &run.items[0];
    assert_eq!(item.state, BulkItemState::Failed);
    assert!(item.timed_out);
    assert_eq!(item.error.as_ref().unwrap().code, ErrorCode::SshTimeout);
    assert!(!item.stdout.contains("late"));

    // Output is capped per stream, and the cap is reported.
    let run = st
        .bulk_command_start(cmd(&ids[..1], "head -c 600000 /dev/zero | tr '\\0' x"))
        .await
        .unwrap();
    let run = wait_run(&st, &run.id, 30).await;
    let item = &run.items[0];
    assert_eq!(item.state, BulkItemState::Completed);
    assert_eq!(item.stdout.len(), crate::services::bulk::MAX_OUTPUT);
    assert!(item.stdout_truncated && !item.stderr_truncated);
    answers.abort();
}

// ----- bulk transfers --------------------------------------------------------

fn docker_sh(container: &str, script: &str) -> String {
    let out = std::process::Command::new("docker")
        .args(["exec", container, "sh", "-c", script])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[tokio::test]
async fn ssh_bulk_upload_download_conflicts_and_retry() {
    if !ssh_enabled() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (st, events) = unlocked(dir.path()).await;
    let answers = auto_answer(st.clone(), events.clone(), HostKeyDecision::AcceptOnce);
    let tag = format!("sshm-p9-{}", std::process::id());
    let remote = format!("/tmp/{tag}");
    for c in [
        "sshm-test-debian13-1",
        "sshm-test-ubuntu2404-1",
        "sshm-test-scp-off-1",
        "sshm-test-sftp-off-1",
    ] {
        docker_sh(
            c,
            &format!(
                "rm -rf {remote}; mkdir -p {remote}/up {remote}/down/sub; chown -R alice {remote}; \
            echo \"$(cat /etc/sshm-test-name)\" > {remote}/down/name.txt; echo nested > {remote}/down/sub/n.txt; \
            chown -R alice {remote}"
            ),
        );
    }
    let deb = st
        .connection_save(None, alice("debian13", "127.0.0.1", 2201))
        .await
        .unwrap();
    let ubu = st
        .connection_save(None, alice("ubuntu2404", "127.0.0.1", 2202))
        .await
        .unwrap();
    let sftp_off = st
        .connection_save(None, alice("sftp-off", "127.0.0.1", 2203))
        .await
        .unwrap();

    // Local sources: a file and a folder, from two different folders.
    let local = dir.path().join("src");
    std::fs::create_dir_all(local.join("folder/inner")).unwrap();
    std::fs::write(local.join("a.txt"), b"version 1").unwrap();
    std::fs::write(local.join("folder/inner/b.txt"), b"bee").unwrap();
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("c.txt"), b"sea").unwrap();
    let sources = vec![
        local.join("a.txt").to_string_lossy().into_owned(),
        local.join("folder").to_string_lossy().into_owned(),
        other.join("c.txt").to_string_lossy().into_owned(),
    ];
    let upload = |protocol, policy, ids: Vec<String>| BulkUploadInput {
        connection_ids: ids,
        sources: sources.clone(),
        destination: format!("{remote}/up"),
        overrides: None,
        protocol,
        conflict_policy: policy,
        confirm_count: None,
    };

    // SFTP to debian, with a per-server destination for ubuntu over SCP.
    let mut first = upload(
        TransferProtocol::Sftp,
        ConflictPolicy::Skip,
        vec![deb.id.clone(), ubu.id.clone()],
    );
    first.overrides = Some([(ubu.id.clone(), format!("{remote}/down/sub"))].into());
    let run = st.bulk_upload_start(first).await.unwrap();
    assert_eq!(run.kind, BulkKind::Upload);
    // Two source folders: two transfers per server.
    assert!(
        run.items.iter().all(|i| i.transfer_ids.len() == 2),
        "{run:?}"
    );
    let run = wait_run(&st, &run.id, 60).await;
    let states = |run: &BulkRun| -> Vec<TransferState> {
        let list = st.transfers.list();
        run.items
            .iter()
            .flat_map(|i| i.transfer_ids.iter())
            .map(|t| list.iter().find(|x| &x.id == t).unwrap().state)
            .collect()
    };
    assert!(
        states(&run).iter().all(|s| *s == TransferState::Completed),
        "{:?}",
        states(&run)
    );
    assert_eq!(
        docker_sh(
            "sshm-test-debian13-1",
            &format!("cat {remote}/up/a.txt {remote}/up/folder/inner/b.txt {remote}/up/c.txt")
        ),
        "version 1beesea"
    );
    assert_eq!(
        docker_sh(
            "sshm-test-ubuntu2404-1",
            &format!("cat {remote}/down/sub/a.txt")
        ),
        "version 1"
    );
    // A destination that does not exist yet is created first.
    let deep = BulkUploadInput {
        sources: vec![local.join("a.txt").to_string_lossy().into_owned()],
        destination: format!("{remote}/new/deep"),
        ..upload(
            TransferProtocol::Scp,
            ConflictPolicy::Skip,
            vec![deb.id.clone()],
        )
    };
    let r = st.bulk_upload_start(deep).await.unwrap();
    wait_run(&st, &r.id, 30).await;
    assert_eq!(
        docker_sh(
            "sshm-test-debian13-1",
            &format!("cat {remote}/new/deep/a.txt")
        ),
        "version 1"
    );
    let list = st.transfers.list();
    assert!(
        list.iter()
            .filter(|t| t.bulk_id.as_deref() == Some(run.id.as_str()))
            .all(|t| t.protocol_fixed && t.conflict_policy == ConflictPolicy::Skip)
    );

    // Conflicts: skip keeps, overwrite replaces, rename adds a copy.
    std::fs::write(local.join("a.txt"), b"version 2").unwrap();
    let only_a = |policy| BulkUploadInput {
        sources: vec![local.join("a.txt").to_string_lossy().into_owned()],
        ..upload(TransferProtocol::Scp, policy, vec![deb.id.clone()])
    };
    let r = st
        .bulk_upload_start(only_a(ConflictPolicy::Skip))
        .await
        .unwrap();
    wait_run(&st, &r.id, 30).await;
    assert_eq!(
        docker_sh("sshm-test-debian13-1", &format!("cat {remote}/up/a.txt")),
        "version 1"
    );
    let r = st
        .bulk_upload_start(only_a(ConflictPolicy::Rename))
        .await
        .unwrap();
    wait_run(&st, &r.id, 30).await;
    let names = docker_sh("sshm-test-debian13-1", &format!("ls {remote}/up"));
    assert!(names.lines().any(|l| l.starts_with("a (1)")), "{names}");
    let r = st
        .bulk_upload_start(only_a(ConflictPolicy::Overwrite))
        .await
        .unwrap();
    wait_run(&st, &r.id, 30).await;
    assert_eq!(
        docker_sh("sshm-test-debian13-1", &format!("cat {remote}/up/a.txt")),
        "version 2"
    );
    // No conflict question was ever asked.
    assert!(
        !st.transfers
            .list()
            .iter()
            .any(|t| t.state == TransferState::WaitingConflict)
    );

    // SFTP chosen explicitly on a server without SFTP: no silent SCP.
    let r = st
        .bulk_upload_start(upload(
            TransferProtocol::Sftp,
            ConflictPolicy::Skip,
            vec![sftp_off.id.clone()],
        ))
        .await
        .unwrap();
    let r = wait_run(&st, &r.id, 30).await;
    let t = st
        .transfers
        .list()
        .into_iter()
        .find(|x| x.id == r.items[0].transfer_ids[0])
        .unwrap();
    assert_eq!(t.state, TransferState::Failed);
    assert_eq!(t.error.unwrap().code, ErrorCode::SftpUnavailable);

    // Download from two servers: one folder each, never mixed.
    let base = dir.path().join("downloads");
    std::fs::create_dir_all(&base).unwrap();
    let twin = st
        .connection_save(None, alice("debian13", "127.0.0.1", 2201))
        .await
        .unwrap();
    let r = st
        .bulk_download_start(BulkDownloadInput {
            connection_ids: vec![deb.id.clone(), ubu.id.clone(), twin.id.clone()],
            sources: vec![
                format!("{remote}/down/name.txt"),
                format!("{remote}/down/sub"),
            ],
            local_base: base.to_string_lossy().into_owned(),
            protocol: TransferProtocol::Sftp,
            conflict_policy: ConflictPolicy::Overwrite,
            confirm_count: None,
        })
        .await
        .unwrap();
    let r = wait_run(&st, &r.id, 60).await;
    assert!(
        states(&r).iter().all(|s| *s == TransferState::Completed),
        "{:?}",
        states(&r)
    );
    let read = |p: &str| std::fs::read_to_string(base.join(p)).unwrap();
    assert_eq!(read("debian13/name.txt").trim(), "debian13");
    assert_eq!(read("ubuntu2404/name.txt").trim(), "ubuntu2404");
    assert_eq!(read("debian13-2/name.txt").trim(), "debian13");
    assert_eq!(read("ubuntu2404/sub/n.txt").trim(), "nested");

    // Retry: a server that fails (destination not writable), then fixed.
    docker_sh(
        "sshm-test-ubuntu2404-1",
        &format!(
            "mkdir -p {remote}/locked && chmod 555 {remote}/locked && chown root {remote}/locked"
        ),
    );
    let mut bad = upload(
        TransferProtocol::Sftp,
        ConflictPolicy::Overwrite,
        vec![deb.id.clone(), ubu.id.clone()],
    );
    bad.sources = vec![local.join("a.txt").to_string_lossy().into_owned()];
    bad.overrides = Some([(ubu.id.clone(), format!("{remote}/locked"))].into());
    let r = st.bulk_upload_start(bad).await.unwrap();
    let r = wait_run(&st, &r.id, 30).await;
    let s = states(&r);
    assert_eq!(s[0], TransferState::Completed);
    assert!(
        matches!(s[1], TransferState::Failed | TransferState::Partial),
        "{s:?}"
    );
    docker_sh(
        "sshm-test-ubuntu2404-1",
        &format!("chown alice {remote}/locked && chmod 755 {remote}/locked"),
    );
    let before = r.items[1].transfer_ids[0].clone();
    let retried = st.bulk_retry_transfers(&r.id).await.unwrap();
    // Only the failed server was retried.
    assert_eq!(retried.items[0].transfer_ids, r.items[0].transfer_ids);
    assert_ne!(retried.items[1].transfer_ids[0], before);
    let retried = wait_run(&st, &retried.id, 30).await;
    assert_eq!(states(&retried)[1], TransferState::Completed);
    assert_eq!(
        docker_sh(
            "sshm-test-ubuntu2404-1",
            &format!("cat {remote}/locked/a.txt")
        ),
        "version 2"
    );

    for c in [
        "sshm-test-debian13-1",
        "sshm-test-ubuntu2404-1",
        "sshm-test-scp-off-1",
        "sshm-test-sftp-off-1",
    ] {
        docker_sh(c, &format!("rm -rf {remote}"));
    }
    answers.abort();
}
