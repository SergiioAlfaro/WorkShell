//! Interactive shell over a remote PTY (ADR-05).
//!
//! The PTY lives on the server (`pty-req`); nothing runs locally. The channel
//! is split so output can be read while input and resizes are written from
//! another task.

use std::time::Duration;

use bytes::Bytes;
use russh::client::Msg;
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Pty};

use crate::client::{SshError, SshSession};

/// Terminal type announced to the server (xterm.js implements it).
pub const TERM: &str = "xterm-256color";
/// Largest size accepted from the UI (protects the server from nonsense).
pub const MAX_COLS: u32 = 1000;
pub const MAX_ROWS: u32 = 500;
const REPLY_TIMEOUT: Duration = Duration::from_secs(15);

/// What the shell is opened with.
#[derive(Debug, Clone)]
pub struct ShellSpec {
    pub cols: u32,
    pub rows: u32,
    /// Sent with `want_reply = false`; servers ignore names they do not
    /// accept (`AcceptEnv`), which is fine.
    pub env: Vec<(String, String)>,
}

/// Something that happened on the shell channel.
#[derive(Debug, PartialEq, Eq)]
pub enum ShellEvent {
    /// Output (stdout and stderr share the PTY, so both arrive here).
    Data(Bytes),
    /// The remote process ended with a status.
    Exit(u32),
    /// The remote process was killed by a signal.
    ExitSignal(String),
    /// The channel is closed (or the connection is gone).
    Closed,
}

/// Reading half: output and end-of-life notifications.
#[derive(Debug)]
pub struct ShellReader(ChannelReadHalf);

/// Writing half: keystrokes, resizes and close.
#[derive(Debug)]
pub struct ShellWriter(ChannelWriteHalf<Msg>);

pub fn clamp_size(cols: u32, rows: u32) -> (u32, u32) {
    (cols.clamp(2, MAX_COLS), rows.clamp(1, MAX_ROWS))
}

/// Terminal modes: backspace sends DEL (what xterm.js sends) and the line
/// discipline knows the input is UTF-8 (so erasing a multibyte character
/// erases all of it).
fn modes() -> [(Pty, u32); 4] {
    [
        (Pty::VERASE, 0x7f),
        (Pty::IUTF8, 1),
        (Pty::TTY_OP_ISPEED, 38400),
        (Pty::TTY_OP_OSPEED, 38400),
    ]
}

impl SshSession {
    /// Opens a session channel with a PTY and a login shell.
    pub async fn open_shell(
        &self,
        spec: &ShellSpec,
    ) -> Result<(ShellReader, ShellWriter), SshError> {
        let (cols, rows) = clamp_size(spec.cols, spec.rows);
        let ch = self
            .handle()
            .channel_open_session()
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))?;
        let (mut read, write) = ch.split();
        for (k, v) in &spec.env {
            write
                .set_env(false, k.as_str(), v.as_str())
                .await
                .map_err(|e| SshError::Protocol(e.to_string()))?;
        }
        write
            .request_pty(true, TERM, cols, rows, 0, 0, &modes())
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))?;
        wait_reply(&mut read, "pty-req").await?;
        write
            .request_shell(true)
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))?;
        wait_reply(&mut read, "shell").await?;
        Ok((ShellReader(read), ShellWriter(write)))
    }
}

async fn wait_reply(read: &mut ChannelReadHalf, what: &str) -> Result<(), SshError> {
    let fut = async {
        loop {
            match read.wait().await {
                Some(ChannelMsg::Success) => return Ok(()),
                Some(ChannelMsg::Failure) => {
                    return Err(SshError::Protocol(format!("server refused {what}")));
                }
                Some(ChannelMsg::Close) | None => {
                    return Err(SshError::Protocol(format!("channel closed during {what}")));
                }
                Some(_) => {}
            }
        }
    };
    tokio::time::timeout(REPLY_TIMEOUT, fut)
        .await
        .map_err(|_| SshError::Timeout)?
}

impl ShellReader {
    /// Waits for the next event. After [`ShellEvent::Closed`] every call
    /// returns `Closed` again.
    pub async fn next(&mut self) -> ShellEvent {
        loop {
            match self.0.wait().await {
                Some(ChannelMsg::Data { data }) => return ShellEvent::Data(data),
                Some(ChannelMsg::ExtendedData { data, .. }) => return ShellEvent::Data(data),
                Some(ChannelMsg::ExitStatus { exit_status }) => {
                    return ShellEvent::Exit(exit_status);
                }
                Some(ChannelMsg::ExitSignal { signal_name, .. }) => {
                    return ShellEvent::ExitSignal(format!("{signal_name:?}"));
                }
                Some(ChannelMsg::Close) | None => return ShellEvent::Closed,
                Some(_) => {} // Eof, window adjustments, replies…
            }
        }
    }
}

impl ShellWriter {
    /// Sends input bytes (waits for the SSH window if the server is slow).
    pub async fn write(&self, data: Bytes) -> Result<(), SshError> {
        self.0
            .data_bytes(data)
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))
    }

    /// Tells the server the new size (`window-change`).
    pub async fn resize(&self, cols: u32, rows: u32) -> Result<(), SshError> {
        let (cols, rows) = clamp_size(cols, rows);
        self.0
            .window_change(cols, rows, 0, 0)
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))
    }

    /// Asks the server to close the channel.
    pub async fn close(&self) {
        let _ = self.0.eof().await;
        let _ = self.0.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_clamped() {
        assert_eq!(clamp_size(0, 0), (2, 1));
        assert_eq!(clamp_size(80, 24), (80, 24));
        assert_eq!(clamp_size(99_999, 99_999), (MAX_COLS, MAX_ROWS));
    }

    #[test]
    fn modes_declare_utf8_and_del() {
        let m = modes();
        assert!(m.contains(&(Pty::VERASE, 0x7f)));
        assert!(m.contains(&(Pty::IUTF8, 1)));
    }
}
