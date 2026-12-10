#![no_main]
//! Any server output: never panics, and whatever is accepted is bounded and
//! consistent (no value is invented).
use libfuzzer_sys::fuzz_target;
use sshm_monitor::Source;
use sshm_monitor::parse::{self, MAX_DISKS, MAX_TEXT};

fuzz_target!(|data: &[u8]| {
    // Sections are taken from the raw input (nonce "ab"), and every parser
    // also runs on the raw lines.
    let mut inputs: Vec<Vec<String>> = parse::sections(data, "ab")
        .into_values()
        .map(|s| s.lines)
        .collect();
    inputs.push(String::from_utf8_lossy(data).lines().map(str::to_owned).collect());
    for lines in &inputs {
        if let Some(c) = parse::cpu_reading(lines) {
            assert!(c.idle <= c.total || c.total < c.idle, "no panic path");
            assert!(c.cores >= 1);
            if let Some(u) = parse::cpu_usage(c, c) {
                assert!((0.0..=100.0).contains(&u));
            }
        }
        for m in [parse::meminfo(lines), parse::free(lines)].into_iter().flatten() {
            assert!(m.available_bytes <= m.total_bytes && m.used_bytes <= m.total_bytes);
            assert_eq!(m.used_bytes + m.available_bytes, m.total_bytes);
        }
        if let Some(d) = parse::df(lines) {
            assert!(d.len() <= MAX_DISKS);
            for x in d {
                assert!(x.mount_point.starts_with('/'));
                assert!(x.mount_point.chars().count() <= MAX_TEXT);
                assert!(!x.filesystem.chars().any(char::is_control));
            }
        }
        let _ = parse::proc_uptime(lines);
        let _ = parse::uptime_cmd(lines);
        for l in [parse::loadavg(lines), parse::uptime_load(lines)].into_iter().flatten() {
            assert!(l.iter().all(|x| x.is_finite() && *x >= 0.0));
        }
        if let Some(os) = parse::os_release(lines) {
            assert!(os.chars().count() <= MAX_TEXT && !os.chars().any(char::is_control));
        }
        if let Some(u) = parse::uname(lines) {
            assert!(!u.system.is_empty() && u.hostname.len() <= 64);
        }
    }
    let _ = Source::ALL;
});
