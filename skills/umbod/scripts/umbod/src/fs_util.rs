//! Shared atomic-write primitive.
//!
//! Extracted from the temp-file + rename recipe in
//! [`crate::state::write_status`] (`src/state.rs:457-518`) so new
//! callers (starting with `src/config.rs`'s `projects.toml`
//! read/write) do not grow yet another private copy. Two older
//! private copies remain as noted debt: `gitignore::write_atomic`
//! (`src/gitignore.rs`) and `state::write_stall_counter`
//! (`src/state.rs`) — both are narrower (fixed filenames, no
//! `StatusResult` error type) and are left untouched here.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::Path;

/// Atomically write `bytes` to `path` via a sibling temp file +
/// [`std::fs::rename`].
///
/// Mirrors [`crate::state::write_status`]'s temp-file recipe exactly:
/// the temp file is named `.<file_name>.tmp` and placed in `path`'s
/// parent directory so the final `rename` stays within one
/// filesystem (and is therefore atomic on POSIX).
///
/// # Errors
///
/// Returns [`std::io::Error`] if:
/// - `path` has no parent directory or no file name (`InvalidInput`);
/// - the temp file cannot be created, written, or fsynced;
/// - the rename into `path` fails.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} has no parent directory", path.display()),
        )
    })?;
    // BORROW: file_name is a borrowed OsStr; we only need it to compose
    // the temp filename, so a single allocation for the temp PathBuf is
    // sufficient.
    let file_name = path.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} has no file name", path.display()),
        )
    })?;
    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(".tmp");
    let tmp_path = parent.join(tmp_name);

    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }

    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::write_atomic;

    #[test]
    fn round_trip_write_then_read_back_equals_input() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("example.txt");
        write_atomic(&path, b"hello atomic world").expect("write_atomic");
        let got = std::fs::read(&path).expect("read back");
        assert_eq!(got, b"hello atomic world");
    }

    #[test]
    fn overwrite_replaces_prior_contents() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("example.txt");
        write_atomic(&path, b"first").expect("first write_atomic");
        write_atomic(&path, b"second, and longer than first").expect("second write_atomic");
        let got = std::fs::read(&path).expect("read back");
        assert_eq!(got, b"second, and longer than first");
    }

    #[test]
    fn missing_parent_directory_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("does-not-exist").join("example.txt");
        let err = write_atomic(&path, b"x").expect_err("missing parent must error");
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    }
}
