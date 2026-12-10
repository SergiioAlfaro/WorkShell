//! Process hardening applied before anything else runs (SECURITY §5, §9).

/// Set to `1` to allow running as root during development only.
const ALLOW_ROOT_ENV: &str = "SSHM_ALLOW_ROOT_FOR_DEVELOPMENT";

#[allow(unsafe_code)]
pub fn apply() {
    // SAFETY: plain libc calls without pointers; called once at start-up
    // before any other thread exists.
    unsafe {
        // Every file and directory the process creates is private
        // (0600 / 0700), including logs and SQLite side files.
        libc::umask(0o077);
        // No core dumps (they could contain keys) and no ptrace attach
        // from other processes of the same user under Yama.
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
    refuse_root();
    webkit_environment();
}

/// WebKitGTK reads these before the first WebView exists, so they are set
/// here, while the process is still single-threaded (ADR-43). Without
/// accelerated compositing the WebKit process uses about half the memory;
/// the user can opt back in with `SSHM_WEBKIT_ACCELERATION=1`, and an
/// explicit `WEBKIT_DISABLE_COMPOSITING_MODE` is always respected.
#[allow(unsafe_code)]
fn webkit_environment() {
    let accelerate = std::env::var("SSHM_WEBKIT_ACCELERATION").as_deref() == Ok("1");
    if !accelerate && std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none() {
        // SAFETY: called from main before any other thread is started.
        unsafe { std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1") };
    }
}

#[allow(unsafe_code)]
fn refuse_root() {
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    if uid == 0 && std::env::var(ALLOW_ROOT_ENV).as_deref() != Ok("1") {
        eprintln!(
            "WorkShell must not run as root. Start it as your normal user.\n\
             WorkShell no debe ejecutarse como root. Inícialo con tu usuario habitual."
        );
        std::process::exit(1);
    }
}
