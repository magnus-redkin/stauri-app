//! Bridge trace written to `bridge-trace.log` in the application data directory.
//!
//! The trace exists for development and scenario runs only: it is written by a
//! debug build started with `STAURI_DEBUG_TRACE=1`. A release build neither
//! creates the file nor sends its lines to logcat, and a leftover file from an
//! earlier run is removed at startup. A write failure never breaks a call.

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

static TRACE_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Whether the trace is on: a debug build with `STAURI_DEBUG_TRACE=1`.
fn enabled_for(debug_build: bool, flag: Option<&str>) -> bool {
    debug_build && flag == Some("1")
}

/// Whether tracing is on, read once from the build profile and
/// `STAURI_DEBUG_TRACE=1` before the application starts.
///
/// Without the flag (or in a release build) every [`line`] is a no-op.
pub fn debug_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let flag = std::env::var("STAURI_DEBUG_TRACE").ok();
        enabled_for(cfg!(debug_assertions), flag.as_deref())
    })
}

/// Sets the application data directory; the file itself is created on the first
/// write.
///
/// When the trace is off, a `bridge-trace.log` left by an earlier run is deleted:
/// it may hold details of an older, more verbose build.
pub fn set_dir(dir: PathBuf) {
    let path = dir.join("bridge-trace.log");
    if !debug_enabled() {
        let _ = std::fs::remove_file(&path);
    }
    let _ = TRACE_PATH.set(path);
}

/// Appends one line with a timestamp. Does nothing unless [`debug_enabled`].
pub fn line(text: &str) {
    if !debug_enabled() {
        return;
    }
    // Android debug builds cannot always be read back with `run-as`, so the same
    // line also goes through the `log` crate: `android_logger` writes it to logcat
    // under the tag `stauri`.
    #[cfg(target_os = "android")]
    log::info!("{text}");
    let Some(path) = TRACE_PATH.get() else { return };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{stamp} {text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_requires_a_debug_build_and_the_flag() {
        assert!(enabled_for(true, Some("1")));
        assert!(!enabled_for(false, Some("1")), "release builds never trace");
        assert!(!enabled_for(true, None));
        assert!(!enabled_for(true, Some("0")));
        assert!(!enabled_for(true, Some("true")));
    }
}
