//! Port knocking (Phase 9, ADR-48).
//!
//! Sends the user's sequence of TCP/UDP knocks from this computer to the
//! server, then waits for the SSH port to accept a TCP connection. That same
//! socket is handed to SSH, so no extra connection is made. Nothing else is
//! ever sent: TCP knocks are plain connection attempts (only the SYN matters),
//! UDP knocks are empty datagrams, no raw sockets or privileges are used and
//! the remote firewall is never touched.
//!
//! The sequence is a shared secret: this module never logs ports.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use sshm_core::model::{KnockProtocol, KnockStep, PortKnocking};
use tokio::net::{TcpStream, UdpSocket};
use tokio_util::sync::CancellationToken;

/// A TCP knock only needs its SYN to leave; refused or unanswered is normal.
pub const TCP_KNOCK_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnockPlan {
    pub steps: Vec<KnockStep>,
    pub delay: Duration,
    pub timeout: Duration,
    pub retries: u32,
    pub retry_interval: Duration,
}

impl KnockPlan {
    /// `None` when knocking is off or has no steps.
    pub fn from_config(k: &PortKnocking) -> Option<Self> {
        k.is_active().then(|| Self {
            steps: k.steps.clone(),
            delay: Duration::from_millis(u64::from(k.delay_ms)),
            timeout: Duration::from_millis(u64::from(k.timeout_ms)),
            retries: k.retries,
            retry_interval: Duration::from_millis(u64::from(k.retry_interval_ms)),
        })
    }

    pub fn attempts(&self) -> u32 {
        self.retries.saturating_add(1)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnockError {
    /// The sequence could not be sent (no route, network down…).
    Send(std::io::ErrorKind),
    /// Every attempt was sent but the SSH port never accepted a connection.
    PortClosed {
        attempts: u32,
    },
    Cancelled,
}

/// Progress of the knocking, for the connection steps and the activity log.
pub trait KnockObserver: Send + Sync {
    fn attempt(&self, _attempt: u32, _of: u32) {}
}

impl KnockObserver for () {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnockReport {
    pub attempts: u32,
    pub elapsed: Duration,
}

async fn sleep_or_cancel(d: Duration, cancel: &CancellationToken) -> Result<(), KnockError> {
    if d.is_zero() {
        return if cancel.is_cancelled() {
            Err(KnockError::Cancelled)
        } else {
            Ok(())
        };
    }
    tokio::select! {
        _ = tokio::time::sleep(d) => Ok(()),
        _ = cancel.cancelled() => Err(KnockError::Cancelled),
    }
}

/// Local errors that mean the knock never left this computer.
fn is_local_failure(kind: std::io::ErrorKind) -> bool {
    use std::io::ErrorKind::*;
    matches!(
        kind,
        NetworkUnreachable | HostUnreachable | NetworkDown | AddrNotAvailable | PermissionDenied
    )
}

async fn knock_once(ip: IpAddr, step: KnockStep) -> Result<(), KnockError> {
    let target = SocketAddr::new(ip, step.port);
    match step.protocol {
        KnockProtocol::Tcp => {
            match tokio::time::timeout(TCP_KNOCK_TIMEOUT, TcpStream::connect(target)).await {
                // Accepted, refused or unanswered: the SYN went out.
                Ok(Ok(_)) | Err(_) => Ok(()),
                Ok(Err(e)) if is_local_failure(e.kind()) => Err(KnockError::Send(e.kind())),
                Ok(Err(_)) => Ok(()),
            }
        }
        KnockProtocol::Udp => {
            let bind: SocketAddr = if ip.is_ipv4() {
                "0.0.0.0:0".parse().expect("addr")
            } else {
                "[::]:0".parse().expect("addr")
            };
            let sock = UdpSocket::bind(bind)
                .await
                .map_err(|e| KnockError::Send(e.kind()))?;
            sock.send_to(&[], target)
                .await
                .map_err(|e| KnockError::Send(e.kind()))?;
            Ok(())
        }
    }
}

/// Sends the whole sequence once, in order, with the configured delay.
pub async fn send_sequence(
    ip: IpAddr,
    plan: &KnockPlan,
    cancel: &CancellationToken,
) -> Result<(), KnockError> {
    for (i, step) in plan.steps.iter().enumerate() {
        if i > 0 {
            sleep_or_cancel(plan.delay, cancel).await?;
        } else if cancel.is_cancelled() {
            return Err(KnockError::Cancelled);
        }
        knock_once(ip, *step).await?;
    }
    Ok(())
}

/// Knocks, then connects to `ssh` (same address) within the timeout;
/// retries the whole sequence as configured. Returns the connected socket.
pub async fn knock_and_connect(
    ssh: SocketAddr,
    plan: &KnockPlan,
    observer: &dyn KnockObserver,
    cancel: &CancellationToken,
) -> Result<(TcpStream, KnockReport), KnockError> {
    let started = Instant::now();
    let attempts = plan.attempts();
    for attempt in 1..=attempts {
        if attempt > 1 {
            sleep_or_cancel(plan.retry_interval, cancel).await?;
        }
        observer.attempt(attempt, attempts);
        send_sequence(ssh.ip(), plan, cancel).await?;
        let connected = tokio::select! {
            r = tokio::time::timeout(plan.timeout, TcpStream::connect(ssh)) => r,
            _ = cancel.cancelled() => return Err(KnockError::Cancelled),
        };
        if let Ok(Ok(socket)) = connected {
            return Ok((
                socket,
                KnockReport {
                    attempts: attempt,
                    elapsed: started.elapsed(),
                },
            ));
        }
    }
    Err(KnockError::PortClosed { attempts })
}

#[cfg(test)]
mod tests {
    //! Local listeners only: no knock ever leaves 127.0.0.1.
    use std::sync::{Arc, Mutex};

    use tokio::net::TcpListener;

    use super::*;

    fn step(port: u16, protocol: KnockProtocol) -> KnockStep {
        KnockStep { port, protocol }
    }

    fn plan(steps: Vec<KnockStep>) -> KnockPlan {
        KnockPlan {
            steps,
            delay: Duration::from_millis(30),
            timeout: Duration::from_millis(300),
            retries: 0,
            retry_interval: Duration::from_millis(50),
        }
    }

    type Log = Arc<Mutex<Vec<(String, Instant)>>>;

    /// Records every TCP connection attempt and UDP datagram it receives.
    async fn listeners(log: Log) -> (u16, u16, u16) {
        let tcp_a = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tcp_b = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let ports = (
            tcp_a.local_addr().unwrap().port(),
            udp.local_addr().unwrap().port(),
            tcp_b.local_addr().unwrap().port(),
        );
        for (name, l) in [("tcp-a", tcp_a), ("tcp-b", tcp_b)] {
            let log = log.clone();
            tokio::spawn(async move {
                while let Ok((_s, _)) = l.accept().await {
                    log.lock().unwrap().push((name.into(), Instant::now()));
                }
            });
        }
        let log2 = log.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            while let Ok((n, _)) = udp.recv_from(&mut buf).await {
                log2.lock()
                    .unwrap()
                    .push((format!("udp:{n}"), Instant::now()));
            }
        });
        ports
    }

    #[test]
    fn plan_from_config_only_when_active() {
        let mut k = PortKnocking::default();
        assert!(KnockPlan::from_config(&k).is_none());
        k.enabled = true;
        assert!(KnockPlan::from_config(&k).is_none(), "enabled but empty");
        k.steps = vec![step(7000, KnockProtocol::Tcp)];
        let p = KnockPlan::from_config(&k).unwrap();
        assert_eq!(
            (p.attempts(), p.delay, p.timeout),
            (3, Duration::from_millis(200), Duration::from_secs(3))
        );
        k.enabled = false;
        assert!(KnockPlan::from_config(&k).is_none(), "configured but off");
    }

    #[tokio::test]
    async fn tcp_and_udp_knocks_arrive_in_order_with_the_delay() {
        let log: Log = Arc::default();
        let (a, u, b) = listeners(log.clone()).await;
        let p = plan(vec![
            step(a, KnockProtocol::Tcp),
            step(u, KnockProtocol::Udp),
            step(b, KnockProtocol::Tcp),
        ]);
        send_sequence("127.0.0.1".parse().unwrap(), &p, &CancellationToken::new())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let got = log.lock().unwrap().clone();
        let names: Vec<_> = got.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["tcp-a", "udp:0", "tcp-b"],
            "order, and UDP datagrams are empty"
        );
        for w in got.windows(2) {
            assert!(
                w[1].1 - w[0].1 >= Duration::from_millis(25),
                "delay between knocks respected"
            );
        }
    }

    #[tokio::test]
    async fn closed_knock_ports_are_not_an_error() {
        // Nothing listens on these ports: refused TCP and lost UDP are normal.
        let free = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let p = plan(vec![
            step(free, KnockProtocol::Tcp),
            step(free, KnockProtocol::Udp),
        ]);
        send_sequence("127.0.0.1".parse().unwrap(), &p, &CancellationToken::new())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn connects_when_the_ssh_port_answers() {
        let log: Log = Arc::default();
        let (a, _, _) = listeners(log.clone()).await;
        let ssh = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = ssh.local_addr().unwrap();
        let (socket, report) = knock_and_connect(
            addr,
            &plan(vec![step(a, KnockProtocol::Tcp)]),
            &(),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(
            socket.peer_addr().unwrap(),
            addr,
            "the socket for SSH is the one that connected"
        );
        assert_eq!(report.attempts, 1);
    }

    /// Counts the attempts it is told about.
    struct Count(Mutex<Vec<(u32, u32)>>);
    impl KnockObserver for Count {
        fn attempt(&self, a: u32, of: u32) {
            self.0.lock().unwrap().push((a, of));
        }
    }

    #[tokio::test]
    async fn retries_the_whole_sequence_then_fails_without_ssh() {
        let log: Log = Arc::default();
        let (a, u, _) = listeners(log.clone()).await;
        // A closed SSH port: bind, then drop, so connecting is refused.
        let closed = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap();
        let mut p = plan(vec![
            step(a, KnockProtocol::Tcp),
            step(u, KnockProtocol::Udp),
        ]);
        p.retries = 2;
        p.retry_interval = Duration::from_millis(80);
        let seen = Count(Mutex::default());
        let started = Instant::now();
        let err = knock_and_connect(closed, &p, &seen, &CancellationToken::new())
            .await
            .unwrap_err();
        assert_eq!(err, KnockError::PortClosed { attempts: 3 });
        assert_eq!(*seen.0.lock().unwrap(), [(1, 3), (2, 3), (3, 3)]);
        assert!(
            started.elapsed() >= Duration::from_millis(160),
            "two retry intervals were waited"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            log.lock().unwrap().len(),
            6,
            "the sequence was sent three times, nothing else"
        );
    }

    #[tokio::test]
    async fn cancelling_stops_between_knocks() {
        let log: Log = Arc::default();
        let (a, _, b) = listeners(log.clone()).await;
        let mut p = plan(vec![
            step(a, KnockProtocol::Tcp),
            step(b, KnockProtocol::Tcp),
        ]);
        p.delay = Duration::from_millis(500);
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            c2.cancel();
        });
        let err = send_sequence("127.0.0.1".parse().unwrap(), &p, &cancel)
            .await
            .unwrap_err();
        assert_eq!(err, KnockError::Cancelled);
        tokio::time::sleep(Duration::from_millis(50)).await;
        let names: Vec<_> = log.lock().unwrap().iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(names, ["tcp-a"], "the second knock was never sent");
    }
}
