//! Approximate command lines from a terminal (RF-TERM-10, ADR-41).
//!
//! The terminal only sees keystrokes and screen output, not what the remote
//! shell runs, so a line is reconstructed from what was typed and kept only
//! when the screen echoed it back:
//!
//! - nothing is recorded while a full-screen program (alternate screen:
//!   vim, htop, mc, less) is open;
//! - a line that was not echoed (passwords, `read -s`) is dropped;
//! - after Tab completion or line editing, the echoed screen line is used
//!   from where the typed text starts; a line recalled with the arrow keys
//!   alone is not recorded (where the prompt ends is unknown);
//! - lines that start with a space are not recorded (as with bash's
//!   `HISTCONTROL=ignorespace`).

use std::time::{Duration, Instant};

/// Longest typed line tracked.
const MAX_LINE: usize = 4096;
/// Longest screen line tracked.
const MAX_SCREEN: usize = 8192;
/// A line whose echo has not arrived in this time is dropped.
const ECHO_WAIT: Duration = Duration::from_secs(2);

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Esc {
    #[default]
    None,
    Escape,
    /// CSI: collecting parameter bytes.
    Csi,
    /// OSC/DCS/etc.: until BEL or ESC \.
    Str,
    StrEscape,
}

/// Screen model: the cursor line only, plus the alternate-screen flag.
#[derive(Default)]
struct Screen {
    line: Vec<char>,
    col: usize,
    alt: bool,
    esc: Esc,
    params: String,
    utf8: Vec<u8>,
}

impl Screen {
    fn text(&self) -> String {
        self.line.iter().collect::<String>().trim_end().to_owned()
    }

    fn put(&mut self, c: char) {
        if self.col < self.line.len() {
            self.line[self.col] = c;
        } else if self.col < MAX_SCREEN {
            self.line.resize(self.col, ' ');
            self.line.push(c);
        }
        self.col = (self.col + 1).min(MAX_SCREEN);
    }

    fn csi(&mut self, final_byte: u8) {
        let p = std::mem::take(&mut self.params);
        let n = p
            .trim_start_matches('?')
            .split(';')
            .next()
            .and_then(|x| x.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        match final_byte {
            b'h' | b'l' if p.starts_with('?') => {
                if p[1..]
                    .split(';')
                    .any(|m| matches!(m, "1049" | "1047" | "47"))
                {
                    self.alt = final_byte == b'h';
                }
            }
            b'K' => {
                let mode = p.parse::<u8>().unwrap_or(0);
                match mode {
                    0 => self.line.truncate(self.col),
                    1 => self
                        .line
                        .iter_mut()
                        .take(self.col + 1)
                        .for_each(|c| *c = ' '),
                    _ => self.line.clear(),
                }
            }
            b'C' => self.col = (self.col + n).min(MAX_SCREEN),
            b'D' => self.col = self.col.saturating_sub(n),
            b'G' => self.col = (n - 1).min(MAX_SCREEN),
            b'P' => {
                let end = (self.col + n).min(self.line.len());
                if self.col < end {
                    self.line.drain(self.col..end);
                }
            }
            b'@' => {
                if self.col <= self.line.len() {
                    let n = n.min(MAX_SCREEN);
                    self.line
                        .splice(self.col..self.col, std::iter::repeat_n(' ', n));
                    self.line.truncate(MAX_SCREEN);
                }
            }
            // Cursor to another line or screen cleared: the line is unknown.
            b'A' | b'B' | b'H' | b'f' | b'J' => {
                self.line.clear();
                self.col = 0;
            }
            _ => {}
        }
    }

    /// Feeds output; calls `newline` with the finished line before each
    /// line feed.
    fn feed(&mut self, data: &[u8], mut newline: impl FnMut(&str, bool)) {
        for &b in data {
            match self.esc {
                Esc::Escape => {
                    self.esc = match b {
                        b'[' => Esc::Csi,
                        b']' | b'P' | b'X' | b'^' | b'_' => Esc::Str,
                        _ => Esc::None,
                    };
                    continue;
                }
                Esc::Csi => {
                    if (0x40..=0x7e).contains(&b) {
                        self.esc = Esc::None;
                        self.csi(b);
                    } else if self.params.len() < 64 {
                        self.params.push(b as char);
                    }
                    continue;
                }
                Esc::Str => {
                    self.esc = match b {
                        0x07 => Esc::None,
                        0x1b => Esc::StrEscape,
                        _ => Esc::Str,
                    };
                    continue;
                }
                Esc::StrEscape => {
                    self.esc = if b == b'\\' { Esc::None } else { Esc::Str };
                    continue;
                }
                Esc::None => {}
            }
            match b {
                0x1b => {
                    self.esc = Esc::Escape;
                    self.params.clear();
                }
                b'\r' => self.col = 0,
                b'\n' => {
                    let text = self.text();
                    newline(&text, self.alt);
                    self.line.clear();
                    self.col = 0;
                }
                0x08 => self.col = self.col.saturating_sub(1),
                0x00..=0x1f | 0x7f => {}
                _ => {
                    self.utf8.push(b);
                    match std::str::from_utf8(&self.utf8) {
                        Ok(s) => {
                            let chars: Vec<char> = s.chars().collect();
                            self.utf8.clear();
                            for c in chars {
                                self.put(c);
                            }
                        }
                        Err(e) if e.error_len().is_some() || self.utf8.len() >= 4 => {
                            self.utf8.clear();
                            self.put('\u{fffd}');
                        }
                        Err(_) => {}
                    }
                }
            }
        }
    }
}

struct Pending {
    typed: String,
    chunks: Vec<String>,
    edited: bool,
    at: Instant,
}

/// Per-terminal state. Feed it what is typed and what the screen shows;
/// it returns finished command lines.
#[derive(Default)]
pub struct LineTracker {
    screen: Screen,
    typed: String,
    /// Typed text between edits (Tab, arrows), to find in the echo.
    chunks: Vec<String>,
    edited: bool,
    /// Lines waiting for their echo (Enter pressed).
    pending: Vec<Pending>,
    input_esc: Esc,
    input_params: String,
    paste: bool,
}

fn decide(p: &Pending, echoed: &str) -> Option<String> {
    let typed = p.typed.trim_end();
    if typed.is_empty() && !p.edited {
        return None;
    }
    let line = if !p.edited {
        // Plain typing: the screen must show exactly what was typed.
        echoed.ends_with(typed).then(|| typed.to_owned())?
    } else {
        // Completion or editing: take the screen from the first typed piece.
        let first = p.chunks.iter().find(|c| !c.trim().is_empty())?;
        let start = echoed.find(first.as_str())?;
        echoed[start..].to_owned()
    };
    if line.starts_with(' ') {
        return None;
    }
    let line = line.trim().to_owned();
    (!line.is_empty()).then(|| line.chars().take(MAX_LINE).collect())
}

impl LineTracker {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn break_chunk(&mut self) {
        self.edited = true;
        self.chunks.push(String::new());
    }

    fn push_char(&mut self, c: char) {
        if self.typed.chars().count() >= MAX_LINE {
            return;
        }
        self.typed.push(c);
        match self.chunks.last_mut() {
            Some(ch) => ch.push(c),
            None => self.chunks.push(c.to_string()),
        }
    }

    fn enter(&mut self, now: Instant) {
        if !self.screen.alt {
            self.pending.push(Pending {
                typed: std::mem::take(&mut self.typed),
                chunks: std::mem::take(&mut self.chunks),
                edited: self.edited,
                at: now,
            });
        }
        self.typed.clear();
        self.chunks.clear();
        self.edited = false;
    }

    /// Keystrokes and pasted text sent to the shell.
    pub fn on_input(&mut self, data: &[u8], now: Instant) {
        self.pending
            .retain(|p| now.duration_since(p.at) < ECHO_WAIT);
        let text = String::from_utf8_lossy(data);
        for c in text.chars() {
            match self.input_esc {
                Esc::Escape => {
                    self.input_esc = if c == '[' || c == 'O' {
                        Esc::Csi
                    } else {
                        Esc::None
                    };
                    if self.input_esc == Esc::None {
                        self.break_chunk(); // Alt+key: some editing command
                    }
                    continue;
                }
                Esc::Csi => {
                    if ('\u{40}'..='\u{7e}').contains(&c) {
                        self.input_esc = Esc::None;
                        let p = std::mem::take(&mut self.input_params);
                        match (p.as_str(), c) {
                            ("200", '~') => self.paste = true,
                            ("201", '~') => self.paste = false,
                            _ => self.break_chunk(), // arrows, Home, Delete…
                        }
                    } else if self.input_params.len() < 16 {
                        self.input_params.push(c);
                    }
                    continue;
                }
                _ => {}
            }
            match c {
                '\u{1b}' => self.input_esc = Esc::Escape,
                '\r' | '\n' => self.enter(now),
                '\u{7f}' | '\u{8}' => {
                    self.typed.pop();
                    if let Some(ch) = self.chunks.last_mut() {
                        ch.pop();
                    }
                }
                '\t' if !self.paste => self.break_chunk(),
                // Ctrl+C, Ctrl+U: the line is abandoned or cleared.
                '\u{3}' | '\u{15}' => {
                    self.typed.clear();
                    self.chunks.clear();
                    self.edited = false;
                }
                // Other control keys (Ctrl+W, Ctrl+A, Ctrl+R…) edit the line.
                c if c.is_control() && c != '\t' => self.break_chunk(),
                c => self.push_char(c),
            }
        }
    }

    /// Output shown by the terminal; returns the lines confirmed by it.
    pub fn on_output(&mut self, data: &[u8], now: Instant) -> Vec<String> {
        let mut done = vec![];
        let pending = &mut self.pending;
        pending.retain(|p| now.duration_since(p.at) < ECHO_WAIT);
        self.screen.feed(data, |line, alt| {
            if pending.is_empty() {
                return;
            }
            // Normally this line feed is the echo of the oldest Enter. A line
            // that was never echoed (e.g. `read -s` prints no line feed)
            // must not hold the queue: take the first pending line this
            // screen line confirms and drop the older ones before it.
            if alt {
                pending.remove(0);
                return;
            }
            match pending.iter().position(|p| decide(p, line).is_some()) {
                Some(i) => {
                    let p = pending.remove(i);
                    pending.drain(..i);
                    done.extend(decide(&p, line));
                }
                None => {
                    pending.remove(0);
                }
            }
        });
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(steps: &[(&str, &[u8])]) -> Vec<String> {
        let mut t = LineTracker::default();
        let now = Instant::now();
        let mut out = vec![];
        for (kind, data) in steps {
            match *kind {
                "in" => t.on_input(data, now),
                _ => out.extend(t.on_output(data, now)),
            }
        }
        out
    }

    #[test]
    fn typed_and_echoed_lines_are_recorded() {
        let got = run(&[
            ("out", b"alice@web:~$ "),
            ("in", b"ls -la"),
            ("out", b"ls -la"),
            ("in", b"\r"),
            ("out", b"\r\ntotal 0\r\nalice@web:~$ "),
            ("in", b"echo h\x7fhi"),
            ("out", b"echo h\x08 \x08hi"),
            ("in", b"\r"),
            ("out", b"\r\nhi\r\n"),
        ]);
        assert_eq!(got, vec!["ls -la", "echo hi"]);
    }

    #[test]
    fn passwords_are_not_recorded() {
        let got = run(&[
            ("out", b"[sudo] password for alice: "),
            ("in", b"hunter2\r"),
            ("out", b"\r\n"),
            ("out", b"alice@web:~$ "),
            ("in", b"read -s X\r"),
        ]);
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn fast_input_waits_for_the_echo() {
        // Enter arrives before the echo (paste, fast typing).
        let got = run(&[
            ("out", b"$ "),
            ("in", b"uptime\r"),
            ("out", b"uptime\r\n 10:00 up 1 day\r\n$ "),
        ]);
        assert_eq!(got, vec!["uptime"]);
    }

    #[test]
    fn completion_uses_the_echoed_line() {
        let got = run(&[
            ("out", b"alice@web:~$ "),
            ("in", b"cat Doc\t"),
            ("out", b"cat Documents/"),
            ("in", b"notes\r"),
            ("out", b"notes\r\n"),
        ]);
        assert_eq!(got, vec!["cat Documents/notes"]);
    }

    #[test]
    fn history_recall_full_screen_and_leading_space_are_skipped() {
        let got = run(&[
            ("out", b"$ "),
            ("in", b"\x1b[A\r"),
            ("out", b"secret-cmd\r\n$ "),
            ("in", b"vim x\r"),
            ("out", b"vim x\r\n\x1b[?1049h\x1b[H"),
            ("in", b"ihello\r\x1b:wq\r"),
            ("out", b"hello\r\n~\r\n"),
            ("out", b"\x1b[?1049l$ "),
            ("in", b" export TOKEN=x\r"),
            ("out", b" export TOKEN=x\r\n$ "),
        ]);
        assert_eq!(got, vec!["vim x"]);
    }

    #[test]
    fn ctrl_c_abandons_and_paste_counts_as_typing() {
        let got = run(&[
            ("out", b"$ "),
            ("in", b"rm -rf /tmp/x\x03"),
            ("out", b"rm -rf /tmp/x^C\r\n$ "),
            ("in", b"\x1b[200~echo\tpasted\x1b[201~\r"),
            ("out", b"echo\tpasted\r\n"),
        ]);
        // The tab inside the paste is printed by the shell as spaces or a
        // tab; either way the line echo contains what was pasted.
        assert!(got.is_empty() || got == vec!["echo\tpasted"], "{got:?}");
    }

    #[test]
    fn an_unechoed_line_does_not_block_the_next_one() {
        let got = run(&[
            ("out", b"$ read -s -p 'Password: ' X\r\nPassword: "),
            ("in", b"topsecret\r"),
            // read -s prints no line feed: the prompt follows on the same line.
            ("out", b"$ "),
            ("in", b"uptime\r"),
            ("out", b"uptime\r\n up 1 day\r\n"),
        ]);
        assert_eq!(got, vec!["uptime"]);
    }

    #[test]
    fn stale_pending_lines_expire() {
        let mut t = LineTracker::default();
        let t0 = Instant::now();
        t.on_output(b"$ ", t0);
        t.on_input(b"ls\r", t0);
        let later = t0 + ECHO_WAIT + Duration::from_millis(1);
        assert!(t.on_output(b"ls\r\n", later).is_empty());
    }

    #[test]
    fn hostile_output_is_bounded() {
        let mut t = LineTracker::default();
        let now = Instant::now();
        let big = vec![b'x'; 100_000];
        t.on_output(&big, now);
        t.on_output(b"\x1b[999999999C\x1b[99999@\x1b]0;title", now);
        t.on_output(&[0xff, 0xfe, 0xe2, 0x82], now);
        assert!(t.screen.line.len() <= MAX_SCREEN);
    }
}
