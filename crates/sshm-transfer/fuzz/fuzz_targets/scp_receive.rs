#![no_main]
//! A hostile `scp -f` peer sending arbitrary bytes: the receiver never
//! panics, never hangs and only produces paths below the requested entry.
use libfuzzer_sys::fuzz_target;
use sshm_transfer::FsResult;
use sshm_transfer::engine::Progress;
use sshm_transfer::scp::{MAX_DEPTH, ReceiveSink, receive};
use tokio_util::sync::CancellationToken;

struct Checker {
    open: bool,
    bytes: u64,
}

fn check(path: &[String]) {
    assert!(!path.is_empty() && path.len() <= MAX_DEPTH + 1);
    assert_eq!(path[0], "top", "top-level name must be the requested one");
    for c in path {
        assert!(!c.is_empty() && c != "." && c != ".." && !c.contains('/') && !c.contains('\0'));
    }
}

impl ReceiveSink for Checker {
    fn dir(&mut self, path: &[String], _mode: u32) -> FsResult<()> {
        check(path);
        Ok(())
    }
    fn file(&mut self, path: &[String], _mode: u32, _size: u64) -> FsResult<()> {
        check(path);
        assert!(!self.open);
        self.open = true;
        Ok(())
    }
    fn write(&mut self, data: &[u8]) -> FsResult<()> {
        assert!(self.open);
        self.bytes += data.len() as u64;
        Ok(())
    }
    fn finish_file(&mut self) -> FsResult<()> {
        assert!(self.open);
        self.open = false;
        Ok(())
    }
    fn warning(&mut self, _path: &[String], _message: &str) {}
}

fuzz_target!(|data: &[u8]| {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    rt.block_on(async {
        let mut r = data;
        let mut w = tokio::io::sink();
        let mut sink = Checker { open: false, bytes: 0 };
        let progress = Progress::default();
        let _ = receive(&mut r, &mut w, "top", &mut sink, &progress, &CancellationToken::new()).await;
        // Data written never exceeds what the peer sent.
        assert!(sink.bytes <= data.len() as u64);
    });
});
