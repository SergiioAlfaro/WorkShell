#![no_main]
//! Any control line: never panics; accepted names are single safe components.
use libfuzzer_sys::fuzz_target;
use sshm_transfer::scp::{Header, parse_header};

fuzz_target!(|data: &[u8]| {
    if let Ok(Header::File { name, mode, .. } | Header::Dir { name, mode }) = parse_header(data) {
        assert!(!name.is_empty() && name != "." && name != "..");
        assert!(!name.contains('/') && !name.contains('\0') && !name.contains('\n'));
        assert!(mode <= 0o777);
    }
});
