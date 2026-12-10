//! Names and POSIX paths (remote paths are always `/`-separated strings).

use crate::error::{FsError, FsResult};

/// Longest name accepted (Linux `NAME_MAX`).
pub const NAME_MAX: usize = 255;

/// A single path component typed by the user (new folder, rename).
pub fn validate_name(name: &str) -> FsResult<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > NAME_MAX
        || name.contains('/')
        || name.contains('\0')
    {
        return Err(FsError::InvalidName);
    }
    Ok(())
}

/// Joins a directory and a name.
pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Parent directory of an absolute path (`/` for `/x`).
pub fn parent(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => trimmed[..i].into(),
    }
}

/// Last component of a path.
pub fn file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Lexically normalises an absolute path: no `.`, `..` or repeated `/`.
/// Relative paths are rejected.
pub fn normalize_absolute(path: &str) -> FsResult<String> {
    if !path.starts_with('/') || path.contains('\0') {
        return Err(FsError::InvalidName);
    }
    let mut parts: Vec<&str> = vec![];
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    Ok(format!("/{}", parts.join("/")))
}

/// `name (1).ext`, `name (2).ext`… — the first candidate for which
/// `exists` is false. Hidden files and extension-less names keep their shape.
pub fn suggest_free_name(name: &str, mut exists: impl FnMut(&str) -> bool) -> String {
    let (stem, ext) = split_ext(name);
    for n in 1..10_000 {
        let candidate = format!("{stem} ({n}){ext}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    format!("{stem} ({}){ext}", sshm_core::ids::new_id())
}

fn split_ext(name: &str) -> (&str, &str) {
    // ".bashrc" has no extension; "a.tar.gz" → ("a.tar", ".gz").
    match name.rfind('.') {
        Some(0) | None => (name, ""),
        Some(i) => (&name[..i], &name[i..]),
    }
}

/// Temporary name next to the final file: hidden, recognisable and unique.
pub fn temp_name(final_name: &str) -> String {
    let id = sshm_core::ids::new_id();
    let short = &id[id.len() - 12..];
    let mut base: String = final_name.chars().take(180).collect();
    if base.starts_with('.') {
        base.remove(0);
    }
    format!(".{base}.sshm-{short}.part")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_validated() {
        for bad in ["", ".", "..", "a/b", "a\0b", &"x".repeat(256)] {
            assert_eq!(validate_name(bad), Err(FsError::InvalidName), "{bad:?}");
        }
        for ok in [
            "a",
            "a b",
            "ñandú 漢字 🚀",
            "-rf",
            ".hidden",
            "it's \"quoted\" $x",
        ] {
            assert!(validate_name(ok).is_ok(), "{ok:?}");
        }
    }

    #[test]
    fn paths() {
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(join("/x", "a"), "/x/a");
        assert_eq!(parent("/x/y/"), "/x");
        assert_eq!(parent("/x"), "/");
        assert_eq!(file_name("/x/y.txt"), "y.txt");
        assert_eq!(normalize_absolute("/a/./b/../c//d").unwrap(), "/a/c/d");
        assert_eq!(normalize_absolute("/../..").unwrap(), "/");
        assert!(normalize_absolute("rel/a").is_err());
    }

    #[test]
    fn free_names() {
        let taken = ["a (1).txt", "a (2).txt"];
        assert_eq!(
            suggest_free_name("a.txt", |n| taken.contains(&n)),
            "a (3).txt"
        );
        assert_eq!(suggest_free_name(".bashrc", |_| false), ".bashrc (1)");
        assert_eq!(suggest_free_name("dir", |_| false), "dir (1)");
        assert_eq!(suggest_free_name("a.tar.gz", |_| false), "a.tar (1).gz");
    }

    #[test]
    fn temp_names_are_hidden_and_unique() {
        let a = temp_name(".x.txt");
        assert!(a.starts_with(".x.txt.sshm-") && a.ends_with(".part"), "{a}");
        assert_ne!(temp_name("x"), temp_name("x"));
        assert!(temp_name(&"y".repeat(255)).len() <= 255);
    }
}
