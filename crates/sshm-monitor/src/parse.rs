//! Strict parsers for the probe output. The output comes from the server and
//! is untrusted: every parser bounds what it accepts and returns `None`
//! rather than guessing. Nothing reaches the interface unparsed.

use std::collections::HashMap;

use crate::model::{Disk, Memory, Source};

/// Most lines kept per section.
pub const MAX_SECTION_LINES: usize = 10_000;
/// Longest text kept from the server (names, versions).
pub const MAX_TEXT: usize = 120;
/// Most filesystems reported.
pub const MAX_DISKS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Ok,
    FileMissing,
    CommandMissing,
    /// Non-zero exit (code as printed, at most 8 characters).
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub lines: Vec<String>,
    pub status: Status,
}

/// Splits the probe output into its sections. Sections that are not closed,
/// sources out of the catalogue and repeated sources are ignored.
pub fn sections(output: &[u8], nonce: &str) -> HashMap<Source, Section> {
    let text = String::from_utf8_lossy(output);
    let begin = format!("@@{nonce} begin ");
    let end = format!("@@{nonce} end ");
    let mut out = HashMap::new();
    let mut open: Option<(Source, Vec<String>)> = None;
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(id) = line.strip_prefix(&begin) {
            open = Source::from_id(id).map(|s| (s, Vec::new()));
            continue;
        }
        if let Some(rest) = line.strip_prefix(&end) {
            let mut parts = rest.splitn(2, ' ');
            let (id, code) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            if let Some((src, mut lines)) = open.take()
                && src.id() == id
                && !out.contains_key(&src)
            {
                // The script prints a newline before the end marker.
                if lines.last().is_some_and(|l| l.is_empty()) {
                    lines.pop();
                }
                let status = match code {
                    "0" => Status::Ok,
                    "nofile" => Status::FileMissing,
                    "nocmd" => Status::CommandMissing,
                    c => Status::Failed(c.chars().take(8).collect()),
                };
                out.insert(src, Section { lines, status });
            }
            continue;
        }
        if let Some((_, lines)) = open.as_mut() {
            if lines.len() >= MAX_SECTION_LINES {
                open = None; // too long: drop the section
            } else {
                lines.push(line.to_owned());
            }
        }
    }
    out
}

/// True if the output contains at least one marker of this probe.
pub fn has_markers(output: &[u8], nonce: &str) -> bool {
    let needle = format!("@@{nonce} ");
    String::from_utf8_lossy(output).contains(&needle)
}

/// Printable text, trimmed and bounded.
pub fn clean_text(s: &str) -> String {
    let t: String = s
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TEXT)
        .collect();
    t.trim().to_owned()
}

// ----- CPU --------------------------------------------------------------

/// Cumulative CPU times from the aggregate `cpu` line of /proc/stat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuReading {
    pub total: u64,
    pub idle: u64,
    pub cores: u32,
}

pub fn cpu_reading(lines: &[String]) -> Option<CpuReading> {
    let first = lines.first()?;
    let mut tok = first.split_whitespace();
    if tok.next()? != "cpu" {
        return None;
    }
    let fields: Vec<u64> = tok.map(|t| t.parse::<u64>().ok()).collect::<Option<_>>()?;
    if fields.len() < 4 || fields.len() > 16 {
        return None;
    }
    // user nice system idle iowait irq softirq steal (guest is inside user).
    let mut total: u64 = 0;
    for f in fields.iter().take(8) {
        total = total.checked_add(*f)?;
    }
    let idle = fields[3].checked_add(fields.get(4).copied().unwrap_or(0))?;
    let cores = lines
        .iter()
        .skip(1)
        .filter(|l| {
            let name = l.split_whitespace().next().unwrap_or("");
            name.len() > 3
                && name.starts_with("cpu")
                && name[3..].bytes().all(|b| b.is_ascii_digit())
        })
        .count();
    Some(CpuReading {
        total,
        idle,
        cores: u32::try_from(cores.max(1)).ok()?,
    })
}

/// Busy percentage between two readings, or `None` if the counters did not
/// advance (or went backwards: reboot, counter reset).
pub fn cpu_usage(prev: CpuReading, now: CpuReading) -> Option<f64> {
    let dt = now.total.checked_sub(prev.total)?;
    let di = now.idle.checked_sub(prev.idle)?;
    if dt == 0 || di > dt {
        return None;
    }
    let busy = 100.0 * (dt - di) as f64 / dt as f64;
    Some((busy * 10.0).round() / 10.0)
}

// ----- Memory -----------------------------------------------------------

fn kib(v: u64) -> Option<u64> {
    v.checked_mul(1024)
}

fn memory(total_k: u64, avail_k: u64, swap: Option<(u64, u64)>) -> Option<Memory> {
    if total_k == 0 || avail_k > total_k {
        return None;
    }
    let (swap_total, swap_used) = match swap {
        Some((t, used)) if used <= t => (Some(kib(t)?), Some(kib(used)?)),
        _ => (None, None),
    };
    Some(Memory {
        total_bytes: kib(total_k)?,
        available_bytes: kib(avail_k)?,
        used_bytes: kib(total_k - avail_k)?,
        swap_total_bytes: swap_total,
        swap_used_bytes: swap_used,
    })
}

/// `/proc/meminfo` (values in kB).
pub fn meminfo(lines: &[String]) -> Option<Memory> {
    let mut m: HashMap<&str, u64> = HashMap::new();
    for l in lines {
        let Some((k, v)) = l.split_once(':') else {
            continue;
        };
        let mut t = v.split_whitespace();
        let (Some(n), unit) = (t.next().and_then(|n| n.parse::<u64>().ok()), t.next()) else {
            continue;
        };
        if unit.is_none_or(|u| u == "kB") {
            m.entry(k.trim()).or_insert(n);
        }
    }
    let total = *m.get("MemTotal")?;
    let avail = match m.get("MemAvailable") {
        Some(a) => *a,
        // Kernels before 3.14.
        None => [
            m.get("MemFree").copied(),
            m.get("Buffers").copied(),
            m.get("Cached").copied(),
            m.get("SReclaimable").copied().or(Some(0)),
        ]
        .into_iter()
        .try_fold(0u64, |acc, x| acc.checked_add(x?))?
        .min(total),
    };
    let swap = match (m.get("SwapTotal"), m.get("SwapFree")) {
        (Some(t), Some(f)) if f <= t => Some((*t, t - f)),
        _ => None,
    };
    memory(total, avail, swap)
}

/// `free -k` from procps or BusyBox (old and new column layouts).
pub fn free(lines: &[String]) -> Option<Memory> {
    let header: Vec<&str> = lines
        .iter()
        .find(|l| l.split_whitespace().any(|t| t == "total"))?
        .split_whitespace()
        .collect();
    let row = |name: &str| -> Option<HashMap<&str, u64>> {
        let l = lines
            .iter()
            .find(|l| l.split_whitespace().next() == Some(name))?;
        let nums: Vec<u64> = l
            .split_whitespace()
            .skip(1)
            .map(|t| t.parse::<u64>().ok())
            .collect::<Option<_>>()?;
        if nums.is_empty() || nums.len() > header.len() {
            return None;
        }
        Some(header.iter().copied().zip(nums).collect())
    };
    let mem = row("Mem:")?;
    let total = *mem.get("total")?;
    let avail = match mem.get("available") {
        Some(a) => *a,
        None => {
            let free = *mem.get("free")?;
            let cache = match mem.get("buff/cache") {
                Some(c) => *c,
                None => mem
                    .get("buffers")
                    .copied()
                    .unwrap_or(0)
                    .checked_add(mem.get("cached").copied().unwrap_or(0))?,
            };
            free.checked_add(cache)?.min(total)
        }
    };
    let swap = row("Swap:").and_then(|s| Some((*s.get("total")?, *s.get("used")?)));
    memory(total, avail, swap)
}

// ----- Disks ------------------------------------------------------------

const PSEUDO_FS: &[&str] = &[
    "tmpfs",
    "devtmpfs",
    "proc",
    "sysfs",
    "devpts",
    "cgroup",
    "cgroup2",
    "udev",
    "none",
    "shm",
    "mqueue",
    "efivarfs",
    "securityfs",
    "pstore",
    "debugfs",
    "tracefs",
    "configfs",
    "fusectl",
    "bpf",
    "hugetlbfs",
    "ramfs",
    "squashfs",
    "nsfs",
    "autofs",
    "binfmt_misc",
];
const PSEUDO_MOUNTS: &[&str] = &["/proc", "/sys", "/dev", "/run", "/snap"];

fn under(path: &str, root: &str) -> bool {
    path == root || path.strip_prefix(root).is_some_and(|r| r.starts_with('/'))
}

/// `df -P -k` or `df -k` (BusyBox wraps long device names onto their own
/// line without `-P`). Pseudo filesystems are left out and a device mounted
/// several times is listed once, at its shortest mount point.
pub fn df(lines: &[String]) -> Option<Vec<Disk>> {
    let mut it = lines.iter();
    if !it.next()?.trim_start().starts_with("Filesystem") {
        return None;
    }
    let mut rows: Vec<Vec<String>> = vec![];
    let mut pending: Option<String> = None;
    for l in it {
        let toks: Vec<String> = l.split_whitespace().map(str::to_owned).collect();
        match (toks.len(), pending.take()) {
            (0, p) => pending = p,
            (1, _) => pending = toks.into_iter().next(),
            (_, Some(dev)) if toks.len() == 5 => {
                let mut r = vec![dev];
                r.extend(toks);
                rows.push(r);
            }
            (_, _) => rows.push(toks),
        }
    }
    let mut valid = 0usize;
    let mut best: HashMap<String, Disk> = HashMap::new();
    for t in rows {
        if t.len() < 6 {
            continue;
        }
        let (Ok(total), Ok(used), Ok(avail)) = (
            t[1].parse::<u64>(),
            t[2].parse::<u64>(),
            t[3].parse::<u64>(),
        ) else {
            continue;
        };
        if !(t[4].ends_with('%') || t[4] == "-") {
            continue;
        }
        let mount = t[5..].join(" ");
        if !mount.starts_with('/') {
            continue;
        }
        valid += 1;
        let fs = &t[0];
        if total == 0
            || PSEUDO_FS.contains(&fs.as_str())
            || PSEUDO_MOUNTS.iter().any(|p| under(&mount, p))
        {
            continue;
        }
        let (Some(total_b), Some(used_b), Some(avail_b)) = (kib(total), kib(used), kib(avail))
        else {
            continue;
        };
        let d = Disk {
            filesystem: clean_text(fs),
            mount_point: clean_text(&mount),
            total_bytes: total_b,
            used_bytes: used_b,
            available_bytes: avail_b,
        };
        let keep = match best.get(fs) {
            Some(old) => {
                (d.mount_point.len(), &d.mount_point) < (old.mount_point.len(), &old.mount_point)
            }
            None => true,
        };
        if keep {
            best.insert(fs.clone(), d);
        }
    }
    if valid == 0 {
        return None;
    }
    let mut disks: Vec<Disk> = best.into_values().collect();
    disks.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    disks.truncate(MAX_DISKS);
    Some(disks)
}

// ----- Uptime and load --------------------------------------------------

/// `/proc/uptime`: seconds since boot.
pub fn proc_uptime(lines: &[String]) -> Option<u64> {
    let v: f64 = lines.first()?.split_whitespace().next()?.parse().ok()?;
    if !v.is_finite() || !(0.0..1e10).contains(&v) {
        return None;
    }
    Some(v as u64)
}

/// The "up …" part of `uptime` (procps, BusyBox): "up 3 days,  2:03",
/// "up 1 day, 10 min", "up 4 min", "up 2:03".
pub fn uptime_cmd(lines: &[String]) -> Option<u64> {
    let line = lines.first()?;
    let rest = &line[line.find(" up ")? + 4..];
    let mut secs: u64 = 0;
    let mut any = false;
    for seg in rest.split(',') {
        let s = seg.trim();
        if s.contains("user") || s.starts_with("load average") {
            break;
        }
        let mut t = s.split_whitespace();
        let first = t.next().unwrap_or("");
        let unit = t.next();
        let add = if let Some((h, m)) = first.split_once(':') {
            let (h, m) = (h.parse::<u64>().ok()?, m.parse::<u64>().ok()?);
            if m >= 60 || unit.is_some() {
                return None;
            }
            h.checked_mul(3600)?.checked_add(m * 60)?
        } else {
            let n: u64 = first.parse().ok()?;
            match unit? {
                "day" | "days" => n.checked_mul(86_400)?,
                "hour" | "hours" | "hr" | "hrs" => n.checked_mul(3600)?,
                "min" | "mins" => n.checked_mul(60)?,
                "sec" | "secs" => n,
                _ => return None,
            }
        };
        secs = secs.checked_add(add)?;
        any = true;
    }
    any.then_some(secs)
}

fn three_loads<'a>(mut it: impl Iterator<Item = &'a str>) -> Option<[f64; 3]> {
    let mut v = [0.0; 3];
    for x in &mut v {
        let n: f64 = it.next()?.trim_end_matches(',').parse().ok()?;
        if !n.is_finite() || !(0.0..1e6).contains(&n) {
            return None;
        }
        *x = n;
    }
    Some(v)
}

/// `/proc/loadavg`.
pub fn loadavg(lines: &[String]) -> Option<[f64; 3]> {
    three_loads(lines.first()?.split_whitespace())
}

/// The "load average: a, b, c" part of `uptime`.
pub fn uptime_load(lines: &[String]) -> Option<[f64; 3]> {
    let line = lines.first()?;
    let i = line.find("load average")?;
    let rest = line[i..].split_once(':')?.1;
    three_loads(rest.split([',', ' ']).filter(|s| !s.is_empty()))
}

// ----- System -----------------------------------------------------------

/// `PRETTY_NAME` (or `NAME VERSION`) from os-release.
pub fn os_release(lines: &[String]) -> Option<String> {
    let mut kv: HashMap<&str, String> = HashMap::new();
    for l in lines {
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let k = k.trim();
        if k.is_empty()
            || !k
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b == b'_' || b.is_ascii_digit())
        {
            continue;
        }
        let v = v.trim();
        let v = v
            .strip_prefix('"')
            .and_then(|x| x.strip_suffix('"'))
            .or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
            .unwrap_or(v);
        let mut out = String::new();
        let mut esc = false;
        for c in v.chars() {
            if esc || c != '\\' {
                out.push(c);
                esc = false;
            } else {
                esc = true;
            }
        }
        kv.entry(k).or_insert(out);
    }
    let name = match kv.get("PRETTY_NAME").filter(|s| !s.trim().is_empty()) {
        Some(p) => p.clone(),
        None => {
            let n = kv.get("NAME")?;
            match kv.get("VERSION") {
                Some(v) => format!("{n} {v}"),
                None => n.clone(),
            }
        }
    };
    let name = clean_text(&name);
    (!name.is_empty()).then_some(name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uname {
    pub system: String,
    pub hostname: String,
    pub release: String,
    pub machine: String,
}

/// `uname -s -n -r -m`: four words on one line.
pub fn uname(lines: &[String]) -> Option<Uname> {
    let t: Vec<&str> = lines.first()?.split_whitespace().collect();
    if t.len() != 4 {
        return None;
    }
    let c = |s: &str| -> Option<String> {
        let s = clean_text(s);
        (!s.is_empty() && s.len() <= 64).then_some(s)
    };
    Some(Uname {
        system: c(t[0])?,
        hostname: c(t[1])?,
        release: c(t[2])?,
        machine: c(t[3])?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> Vec<String> {
        s.lines().map(str::to_owned).collect()
    }

    #[test]
    fn sections_are_delimited_by_the_nonce() {
        let out = b"junk\n@@ab begin meminfo\nMemTotal: 1 kB\n\n@@ab end meminfo 0\n\
@@ab begin free\n\n@@ab end free nocmd\n@@ab begin dfp\nx\n\n@@ab end dfp 1\n\
@@zz begin uname\nfake\n\n@@zz end uname 0\n@@ab begin stat\nunclosed\n";
        let s = sections(out, "ab");
        assert_eq!(s[&Source::ProcMeminfo].lines, vec!["MemTotal: 1 kB"]);
        assert_eq!(s[&Source::ProcMeminfo].status, Status::Ok);
        assert_eq!(s[&Source::Free].status, Status::CommandMissing);
        assert!(s[&Source::Free].lines.is_empty());
        assert_eq!(s[&Source::DfPosix].status, Status::Failed("1".into()));
        assert!(!s.contains_key(&Source::Uname), "other nonce");
        assert!(!s.contains_key(&Source::ProcStat), "not closed");
        assert!(has_markers(out, "ab") && !has_markers(out, "cd"));
    }

    #[test]
    fn a_file_cannot_close_or_repeat_a_section() {
        // An "end" with another id discards the open section.
        let out = b"@@n begin osrel\nNAME=x\n@@n end uname 0\n\n@@n end osrel 0\n";
        assert!(sections(out, "n").is_empty());
        // A repeated section keeps the first one.
        let out = b"@@n begin osrel\nNAME=x\n\n@@n end osrel 0\n\
@@n begin osrel\nNAME=y\n\n@@n end osrel 0\n";
        let s = sections(out, "n");
        assert_eq!(s.len(), 1);
        assert_eq!(s[&Source::OsRelease].lines, vec!["NAME=x"]);
    }

    #[test]
    fn cpu_from_proc_stat() {
        let a = cpu_reading(&l(
            "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400\ncpu1 50 0 50 400",
        ))
        .unwrap();
        assert_eq!((a.total, a.idle, a.cores), (1000, 800, 2));
        let b = cpu_reading(&l("cpu  200 0 200 1600 0 0 0 0 0 0")).unwrap();
        assert_eq!(cpu_usage(a, b), Some(20.0));
        assert_eq!(cpu_usage(b, a), None, "counters went back");
        assert_eq!(cpu_usage(a, a), None);
        assert!(cpu_reading(&l("cpu0 1 2 3 4")).is_none());
        assert!(cpu_reading(&l("cpu 1 2 x 4")).is_none());
        assert!(
            cpu_reading(&l("cpu 18446744073709551615 1 0 0")).is_none(),
            "overflow"
        );
    }

    #[test]
    fn memory_from_meminfo_and_free() {
        let m = meminfo(&l(
            "MemTotal:        8000000 kB\nMemFree: 1000000 kB\nMemAvailable:    6000000 kB\nSwapTotal: 100 kB\nSwapFree: 40 kB",
        ))
        .unwrap();
        assert_eq!(m.total_bytes, 8_000_000 * 1024);
        assert_eq!(m.used_bytes, 2_000_000 * 1024);
        assert_eq!(m.swap_used_bytes, Some(60 * 1024));
        let old = meminfo(&l(
            "MemTotal: 1000 kB\nMemFree: 100 kB\nBuffers: 50 kB\nCached: 250 kB",
        ))
        .unwrap();
        assert_eq!(old.available_bytes, 400 * 1024);
        assert!(meminfo(&l("MemTotal: 10 kB\nMemAvailable: 20 kB")).is_none());
        assert!(meminfo(&[]).is_none());

        let procps = free(&l(
            "               total        used        free      shared  buff/cache   available\n\
Mem:         8216304      328768     4000148       14740     3887388     7570248\n\
Swap:              0           0           0",
        ))
        .unwrap();
        assert_eq!(procps.available_bytes, 7_570_248 * 1024);
        assert_eq!(procps.swap_total_bytes, Some(0));
        let old_bb = free(&l(
            "             total       used       free     shared    buffers     cached\n\
Mem:          1000        900        100          0         50        250\n\
-/+ buffers/cache:        600        400\nSwap:            0          0          0",
        ))
        .unwrap();
        assert_eq!(old_bb.available_bytes, 400 * 1024);
        assert!(free(&l("total used\nMem: 1 2 3 4")).is_none());
    }

    #[test]
    fn disks_from_df() {
        let d = df(&l(
            "Filesystem     1024-blocks     Used Available Capacity Mounted on\n\
overlay          264212084 56071528  19582592      74% /\n\
tmpfs                65536        0     65536       0% /dev\n\
/dev/vda1        264212084 56071528  19582592      74% /etc/hosts\n\
/dev/vda1        264212084 56071528  19582592      74% /keys\n\
/dev/sdb1             1000      500       500      50% /mnt/my disk\n\
proc                     0        0         0       0% /proc",
        ))
        .unwrap();
        let mounts: Vec<&str> = d.iter().map(|x| x.mount_point.as_str()).collect();
        assert_eq!(mounts, vec!["/", "/keys", "/mnt/my disk"]);
        assert_eq!(d[2].used_bytes, 500 * 1024);
        // BusyBox without -P wraps long device names.
        let w = df(&l(
            "Filesystem           1K-blocks      Used Available Use% Mounted on\n\
/dev/mapper/very-long-volume-name\n                       1000       100       900  10% /data",
        ))
        .unwrap();
        assert_eq!(w[0].filesystem, "/dev/mapper/very-long-volume-name");
        assert!(df(&l("not df")).is_none());
        assert!(df(&l("Filesystem x\ngarbage line here x y z")).is_none());
    }

    #[test]
    fn uptime_huge_hours_is_rejected_not_panic() {
        // Found by fuzzing (probe_output): h * 3600 overflowed.
        let l = vec![" 10:00:00 up 99999999999999999:00,  1 user".to_string()];
        assert_eq!(uptime_cmd(&l), None);
        let l = vec![" 10:00:00 up 2:03,  1 user".to_string()];
        assert_eq!(uptime_cmd(&l), Some(2 * 3600 + 3 * 60));
    }

    #[test]
    fn uptime_and_load() {
        assert_eq!(proc_uptime(&l("12345.67 99.0")), Some(12345));
        assert_eq!(proc_uptime(&l("-1 0")), None);
        let cases = [
            (
                " 20:52:07 up 4 min,  0 users,  load average: 1.52, 0.71, 0.26",
                240,
            ),
            (
                " 10:00:00 up 3 days,  2:03,  1 user,  load average: 0.00, 0.01, 0.05",
                3 * 86400 + 2 * 3600 + 180,
            ),
            (
                " 10:00:00 up 1 day, 10 min,  load average: 0.00, 0.00, 0.00",
                86400 + 600,
            ),
            (
                " 10:00:00 up  2:03,  load average: 0.10, 0.20, 0.30",
                2 * 3600 + 180,
            ),
        ];
        for (s, want) in cases {
            assert_eq!(uptime_cmd(&l(s)), Some(want), "{s}");
        }
        assert_eq!(uptime_load(&l(cases[0].0)), Some([1.52, 0.71, 0.26]));
        assert_eq!(uptime_cmd(&l("no uptime here")), None);
        assert_eq!(
            loadavg(&l("0.50 0.40 0.30 1/123 456")),
            Some([0.5, 0.4, 0.3])
        );
        assert_eq!(loadavg(&l("NaN 1 1")), None);
    }

    #[test]
    fn os_release_and_uname() {
        assert_eq!(
            os_release(&l(
                "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nID=ubuntu"
            ))
            .as_deref(),
            Some("Ubuntu 24.04.1 LTS")
        );
        assert_eq!(
            os_release(&l("NAME=Alpine Linux\nVERSION=3.20")).as_deref(),
            Some("Alpine Linux 3.20")
        );
        assert_eq!(
            os_release(&l("PRETTY_NAME=\"a\\u001b[31mb\"")).as_deref(),
            Some("au001b[31mb")
        );
        assert_eq!(os_release(&l("garbage")), None);
        let u = uname(&l("Linux web-01 6.8.0-49-generic x86_64")).unwrap();
        assert_eq!((u.system.as_str(), u.machine.as_str()), ("Linux", "x86_64"));
        assert!(uname(&l("Linux host")).is_none());
        let long = "x".repeat(200);
        assert!(uname(&l(&format!("Linux {long} 1 x"))).is_none());
    }

    #[test]
    fn text_is_cleaned_and_bounded() {
        assert_eq!(clean_text(" a\u{1b}[2Jb\u{7}c "), "a[2Jbc");
        assert_eq!(clean_text(&"é".repeat(500)).chars().count(), MAX_TEXT);
    }
}
