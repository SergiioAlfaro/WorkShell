//! One monitor per session: runs the probe, falls back per metric
//! (RF-MON-04) and remembers which source works so that the usual sample
//! needs a single `exec` channel.

use std::collections::HashMap;
use std::future::Future;

use crate::model::{Attempt, Cpu, Metric, Problem, Sample, Source, SystemInfo, Unavailable};
use crate::parse::{self, CpuReading, Section, Status};
use crate::script;

/// Runs one probe command on the server (an `exec` channel).
pub trait Runner {
    type Error;
    fn run(&self, command: String) -> impl Future<Output = Result<Vec<u8>, Self::Error>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Cpu,
    Memory,
    Disks,
    Uptime,
    Load,
    Os,
}

const KINDS: [Kind; 6] = [
    Kind::Cpu,
    Kind::Memory,
    Kind::Disks,
    Kind::Uptime,
    Kind::Load,
    Kind::Os,
];

fn chain(k: Kind) -> &'static [Source] {
    match k {
        Kind::Cpu => &[Source::ProcStat],
        Kind::Memory => &[Source::ProcMeminfo, Source::Free],
        Kind::Disks => &[Source::DfPosix, Source::Df],
        Kind::Uptime => &[Source::ProcUptime, Source::Uptime],
        Kind::Load => &[Source::ProcLoadavg, Source::Uptime],
        Kind::Os => &[Source::OsRelease, Source::UsrLibOsRelease],
    }
}

/// Every this many samples the primary sources are tried again, in case
/// they came back (e.g. a tool was installed).
pub const RETRY_PRIMARY_EVERY: u64 = 60;

/// A parsed value of any metric.
enum Value {
    Cpu(CpuReading),
    Memory(crate::model::Memory),
    Disks(Vec<crate::model::Disk>),
    Uptime(u64),
    Load([f64; 3]),
    Os(String),
}

fn parse_for(kind: Kind, src: Source, lines: &[String]) -> Option<Value> {
    use parse as p;
    Some(match (kind, src) {
        (Kind::Cpu, Source::ProcStat) => Value::Cpu(p::cpu_reading(lines)?),
        (Kind::Memory, Source::ProcMeminfo) => Value::Memory(p::meminfo(lines)?),
        (Kind::Memory, Source::Free) => Value::Memory(p::free(lines)?),
        (Kind::Disks, _) => Value::Disks(p::df(lines)?),
        (Kind::Uptime, Source::ProcUptime) => Value::Uptime(p::proc_uptime(lines)?),
        (Kind::Uptime, Source::Uptime) => Value::Uptime(p::uptime_cmd(lines)?),
        (Kind::Load, Source::ProcLoadavg) => Value::Load(p::loadavg(lines)?),
        (Kind::Load, Source::Uptime) => Value::Load(p::uptime_load(lines)?),
        (Kind::Os, _) => Value::Os(p::os_release(lines)?),
        _ => return None,
    })
}

/// Turns a section into a value or the reason there is none. A command that
/// failed but still printed a usable answer (e.g. `df` with one unreadable
/// mount) counts as a success.
fn evaluate(kind: Kind, src: Source, section: Option<&Section>) -> Result<Value, Problem> {
    let Some(sec) = section else {
        return Err(Problem::NoOutput);
    };
    match &sec.status {
        Status::FileMissing => Err(Problem::FileMissing),
        Status::CommandMissing => Err(Problem::CommandMissing),
        Status::Ok => parse_for(kind, src, &sec.lines).ok_or(Problem::UnexpectedOutput),
        Status::Failed(code) => {
            parse_for(kind, src, &sec.lines).ok_or_else(|| Problem::Failed { code: code.clone() })
        }
    }
}

pub struct Sampler {
    preferred: HashMap<Kind, usize>,
    prev_cpu: Option<CpuReading>,
    samples: u64,
    now: fn() -> i64,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

impl Sampler {
    pub fn new() -> Self {
        Self {
            preferred: HashMap::new(),
            prev_cpu: None,
            samples: 0,
            now: now_ms,
        }
    }

    /// Takes one sample. Usually one `exec`; one more per round of fallbacks
    /// (at most three in total). An error means the probe could not run at
    /// all (connection lost, timeout): no metric is reported for this tick.
    pub async fn sample<R: Runner>(&mut self, runner: &R) -> Result<Sample, R::Error> {
        if self.samples.is_multiple_of(RETRY_PRIMARY_EVERY) {
            self.preferred.clear();
        }
        self.samples += 1;

        // Order in which each metric tries its sources: the preferred one
        // first, then the rest of the chain, then the ones before it.
        let order: HashMap<Kind, Vec<Source>> = KINDS
            .iter()
            .map(|k| {
                let c = chain(*k);
                let start = self.preferred.get(k).copied().unwrap_or(0).min(c.len() - 1);
                (*k, c[start..].iter().chain(&c[..start]).copied().collect())
            })
            .collect();
        let mut attempts: HashMap<Kind, Vec<Attempt>> = HashMap::new();
        let mut values: HashMap<Kind, (Value, Source)> = HashMap::new();
        let mut uname: Option<Result<parse::Uname, Problem>> = None;
        let mut any_markers = false;

        for round in 0..3 {
            let mut sources: Vec<Source> = vec![];
            if round == 0 {
                sources.push(Source::Uname);
            }
            for k in KINDS {
                if values.contains_key(&k) {
                    continue;
                }
                if let Some(s) = order[&k].get(round)
                    && !sources.contains(s)
                {
                    sources.push(*s);
                }
            }
            if sources.is_empty() {
                break;
            }
            let nonce = script::new_nonce();
            let out = runner.run(script::command(&sources, &nonce)).await?;
            any_markers |= parse::has_markers(&out, &nonce);
            let secs = parse::sections(&out, &nonce);
            if round == 0 {
                let u = secs.get(&Source::Uname);
                uname = Some(match u.map(|s| &s.status) {
                    None => Err(Problem::NoOutput),
                    Some(Status::CommandMissing) => Err(Problem::CommandMissing),
                    Some(Status::FileMissing) => Err(Problem::FileMissing),
                    Some(st) => parse::uname(&u.map(|s| s.lines.clone()).unwrap_or_default())
                        .ok_or(match st {
                            Status::Failed(c) => Problem::Failed { code: c.clone() },
                            _ => Problem::UnexpectedOutput,
                        }),
                });
                if !any_markers {
                    return Ok(self.everything(Unavailable::UnsupportedServer));
                }
                if let Some(Ok(u)) = &uname
                    && u.system != "Linux"
                {
                    let system = u.system.clone();
                    return Ok(self.everything(Unavailable::NotLinux { system }));
                }
            }
            for k in KINDS {
                if values.contains_key(&k) {
                    continue;
                }
                let Some(src) = order[&k].get(round).copied() else {
                    continue;
                };
                match evaluate(k, src, secs.get(&src)) {
                    Ok(v) => {
                        let idx = chain(k).iter().position(|s| *s == src).unwrap_or(0);
                        self.preferred.insert(k, idx);
                        values.insert(k, (v, src));
                    }
                    Err(problem) => attempts.entry(k).or_default().push(Attempt {
                        source: src,
                        label: src.label().to_owned(),
                        problem,
                    }),
                }
            }
            if KINDS
                .iter()
                .all(|k| values.contains_key(k) || order[k].len() <= round + 1)
            {
                break;
            }
        }

        let mut take = |k: Kind| -> Result<(Value, Source), Unavailable> {
            values.remove(&k).ok_or_else(|| Unavailable::Sources {
                attempts: attempts.remove(&k).unwrap_or_default(),
            })
        };

        let cpu = match take(Kind::Cpu) {
            Ok((Value::Cpu(now), source)) => {
                let m = match self.prev_cpu.and_then(|p| parse::cpu_usage(p, now)) {
                    Some(usage_percent) => Metric::Available {
                        value: Cpu {
                            usage_percent,
                            cores: now.cores,
                        },
                        source,
                    },
                    None => Metric::Pending,
                };
                self.prev_cpu = Some(now);
                m
            }
            Ok(_) => Metric::Pending,
            Err(r) => Metric::Unavailable { reason: r },
        };
        let memory = match take(Kind::Memory) {
            Ok((Value::Memory(value), source)) => Metric::Available { value, source },
            Ok(_) => unreachable!("memory parser returns memory"),
            Err(r) => Metric::Unavailable { reason: r },
        };
        let disks = match take(Kind::Disks) {
            Ok((Value::Disks(value), source)) => Metric::Available { value, source },
            Ok(_) => unreachable!("df parser returns disks"),
            Err(r) => Metric::Unavailable { reason: r },
        };
        let uptime_seconds = match take(Kind::Uptime) {
            Ok((Value::Uptime(value), source)) => Metric::Available { value, source },
            Ok(_) => unreachable!("uptime parser returns seconds"),
            Err(r) => Metric::Unavailable { reason: r },
        };
        let load = match take(Kind::Load) {
            Ok((Value::Load(value), source)) => Metric::Available { value, source },
            Ok(_) => unreachable!("load parser returns loads"),
            Err(r) => Metric::Unavailable { reason: r },
        };
        let system = match (take(Kind::Os), uname) {
            (Ok((Value::Os(os), source)), u) => {
                let u = u.and_then(Result::ok);
                Metric::Available {
                    value: SystemInfo {
                        os: Some(os),
                        kernel: u.as_ref().map(|u| format!("{} {}", u.system, u.release)),
                        hostname: u.as_ref().map(|u| u.hostname.clone()),
                        arch: u.map(|u| u.machine),
                    },
                    source,
                }
            }
            (_, Some(Ok(u))) => Metric::Available {
                value: SystemInfo {
                    os: None,
                    kernel: Some(format!("{} {}", u.system, u.release)),
                    hostname: Some(u.hostname),
                    arch: Some(u.machine),
                },
                source: Source::Uname,
            },
            (Err(Unavailable::Sources { mut attempts }), u) => {
                if let Some(Err(problem)) = u {
                    attempts.push(Attempt {
                        source: Source::Uname,
                        label: Source::Uname.label().to_owned(),
                        problem,
                    });
                }
                Metric::Unavailable {
                    reason: Unavailable::Sources { attempts },
                }
            }
            (Err(r), _) => Metric::Unavailable { reason: r },
            (Ok(_), _) => unreachable!("os parser returns text"),
        };
        Ok(Sample {
            taken_at: (self.now)(),
            cpu,
            memory,
            disks,
            uptime_seconds,
            load,
            system,
        })
    }

    fn everything(&mut self, reason: Unavailable) -> Sample {
        self.prev_cpu = None;
        macro_rules! u {
            () => {
                Metric::Unavailable {
                    reason: reason.clone(),
                }
            };
        }
        Sample {
            taken_at: (self.now)(),
            cpu: u!(),
            memory: u!(),
            disks: u!(),
            uptime_seconds: u!(),
            load: u!(),
            system: u!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A fake server: answers each probe from a table of section bodies
    /// (`None` = file or command missing) and records the commands.
    struct Fake {
        answers: Mutex<HashMap<Source, Option<String>>>,
        commands: Mutex<Vec<String>>,
        system: &'static str,
    }

    impl Fake {
        fn linux() -> Self {
            let mut a = HashMap::new();
            a.insert(
                Source::ProcStat,
                Some("cpu  100 0 100 800 0 0 0 0\ncpu0 1 1 1 1".into()),
            );
            a.insert(
                Source::ProcMeminfo,
                Some("MemTotal: 1000 kB\nMemAvailable: 600 kB".into()),
            );
            a.insert(
                Source::Free,
                Some(
                    "  total used free shared buff/cache available\nMem: 1000 500 100 0 400 500"
                        .into(),
                ),
            );
            a.insert(
                Source::DfPosix,
                Some("Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 100 40 60 40% /".into()),
            );
            a.insert(Source::Df, None);
            a.insert(Source::ProcUptime, Some("100.5 10".into()));
            a.insert(
                Source::Uptime,
                Some(" 10:00 up 5 min,  load average: 0.1, 0.2, 0.3".into()),
            );
            a.insert(Source::ProcLoadavg, Some("1.0 2.0 3.0 1/1 1".into()));
            a.insert(Source::OsRelease, Some("PRETTY_NAME=\"Test OS\"".into()));
            a.insert(Source::UsrLibOsRelease, None);
            Self {
                answers: Mutex::new(a),
                commands: Mutex::new(vec![]),
                system: "Linux",
            }
        }
        fn set(&self, s: Source, v: Option<&str>) {
            self.answers.lock().unwrap().insert(s, v.map(str::to_owned));
        }
        fn runs(&self) -> usize {
            self.commands.lock().unwrap().len()
        }
    }

    impl Runner for Fake {
        type Error = ();
        async fn run(&self, command: String) -> Result<Vec<u8>, ()> {
            let (nonce, sources) = script::decode(&command).expect("catalogue command");
            let mut out = String::new();
            let answers = self.answers.lock().unwrap();
            for src in sources {
                out.push_str(&format!("@@{nonce} begin {}\n", src.id()));
                let body = if src == Source::Uname {
                    Some(format!("{} host 6.1.0 x86_64", self.system))
                } else {
                    answers.get(&src).cloned().flatten()
                };
                match body {
                    Some(b) => out.push_str(&format!("{b}\n\n@@{nonce} end {} 0\n", src.id())),
                    None => {
                        let code = if src.label().starts_with('/') {
                            "nofile"
                        } else {
                            "nocmd"
                        };
                        out.push_str(&format!("\n@@{nonce} end {} {code}\n", src.id()));
                    }
                }
            }
            drop(answers);
            self.commands.lock().unwrap().push(command);
            Ok(out.into_bytes())
        }
    }

    #[tokio::test]
    async fn one_exec_per_sample_and_cpu_needs_two_readings() {
        let f = Fake::linux();
        let mut s = Sampler::new();
        let a = s.sample(&f).await.unwrap();
        assert_eq!(f.runs(), 1);
        assert_eq!(a.cpu, Metric::Pending);
        assert_eq!(a.memory.value().unwrap().used_bytes, 400 * 1024);
        assert_eq!(a.disks.value().unwrap()[0].mount_point, "/");
        assert_eq!(a.uptime_seconds.value(), Some(&100));
        assert_eq!(a.load.value(), Some(&[1.0, 2.0, 3.0]));
        let sys = a.system.value().unwrap();
        assert_eq!(sys.os.as_deref(), Some("Test OS"));
        assert_eq!(sys.kernel.as_deref(), Some("Linux 6.1.0"));
        f.set(Source::ProcStat, Some("cpu  150 0 150 900 0 0 0 0"));
        let b = s.sample(&f).await.unwrap();
        assert_eq!(f.runs(), 2);
        let Metric::Available { value, source } = &b.cpu else {
            panic!()
        };
        assert_eq!((value.usage_percent, *source), (50.0, Source::ProcStat));
        // Fallback sources are not requested while the primary ones work.
        assert!(!f.commands.lock().unwrap()[1].contains("free -k"));
    }

    #[tokio::test]
    async fn falls_back_then_reports_every_attempt() {
        let f = Fake::linux();
        let mut s = Sampler::new();
        f.set(Source::ProcMeminfo, Some("")); // e.g. hidden by a bind mount
        let a = s.sample(&f).await.unwrap();
        assert_eq!(f.runs(), 2, "one more round for the fallback");
        assert!(matches!(
            a.memory,
            Metric::Available {
                source: Source::Free,
                ..
            }
        ));
        // The fallback is remembered: back to one exec.
        s.sample(&f).await.unwrap();
        assert_eq!(f.runs(), 3);
        // Without free either: unavailable, both attempts listed, never 0.
        f.set(Source::Free, None);
        let c = s.sample(&f).await.unwrap();
        let Metric::Unavailable {
            reason: Unavailable::Sources { attempts },
        } = c.memory
        else {
            panic!("{:?}", c.memory)
        };
        let got: Vec<(Source, Problem)> = attempts
            .into_iter()
            .map(|a| (a.source, a.problem))
            .collect();
        assert_eq!(
            got,
            vec![
                (Source::Free, Problem::CommandMissing),
                (Source::ProcMeminfo, Problem::UnexpectedOutput)
            ]
        );
        // df missing: disks unavailable, the others still work.
        f.set(Source::DfPosix, None);
        let d = s.sample(&f).await.unwrap();
        assert!(matches!(d.disks, Metric::Unavailable { .. }));
        assert!(d.uptime_seconds.value().is_some());
    }

    #[tokio::test]
    async fn not_linux_and_no_shell() {
        let mut f = Fake::linux();
        f.system = "FreeBSD";
        let a = Sampler::new().sample(&f).await.unwrap();
        assert_eq!(
            a.memory,
            Metric::Unavailable {
                reason: Unavailable::NotLinux {
                    system: "FreeBSD".into()
                }
            }
        );
        struct NoShell;
        impl Runner for NoShell {
            type Error = ();
            async fn run(&self, _: String) -> Result<Vec<u8>, ()> {
                Ok(b"'exec' is not recognized as an internal or external command".to_vec())
            }
        }
        let b = Sampler::new().sample(&NoShell).await.unwrap();
        assert_eq!(
            b.cpu,
            Metric::Unavailable {
                reason: Unavailable::UnsupportedServer
            }
        );
    }

    #[tokio::test]
    async fn commands_come_only_from_the_catalogue() {
        // The fake rejects (panics on) anything that is not exactly a
        // catalogue script; exercise every fallback path.
        let f = Fake::linux();
        let mut s = Sampler::new();
        f.set(Source::ProcMeminfo, None);
        f.set(Source::ProcUptime, None);
        f.set(Source::OsRelease, None);
        f.set(Source::DfPosix, Some("garbage"));
        for _ in 0..3 {
            s.sample(&f).await.unwrap();
        }
        assert!(f.runs() >= 4);
        for c in f.commands.lock().unwrap().iter() {
            assert!(script::decode(c).is_some(), "{c}");
        }
    }
}
