//! A live, words-only stderr progress line for long-running scans.
//!
//! [`ProgressLine`] owns one background thread that redraws a single
//! terminal line — `\r\x1b[2K<rendered text>` — at a fixed cadence.
//! Every early-return/error path is covered the same way a normal
//! completion is: [`ProgressLine::finish`] and this type's [`Drop`]
//! impl both stop the thread, and the thread itself (not the caller)
//! erases the line before it exits, so there is exactly one place that
//! decides whether an erase is owed (something was actually drawn) and
//! it can never be skipped by an early return.
//!
//! Per the output canon (R04), the rendered text is words only — no
//! spinner glyphs, no [`crate::ux::render::doc::RETIRED_GLYPHS`].

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// How often the line redraws once the initial delay has elapsed.
const REDRAW_INTERVAL: Duration = Duration::from_millis(100);

/// How often the background thread re-checks the stop flag while
/// waiting out a delay or interval, so [`ProgressLine::finish`] (or a
/// drop) never has to block for a full [`REDRAW_INTERVAL`] before the
/// thread notices it should stop.
const STOP_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// The production initial delay before the first draw: long enough
/// that a fast scan never flashes a line the PI has no time to read.
const PRODUCTION_DELAY: Duration = Duration::from_millis(250);

/// A live stderr progress line, or a no-op handle when disabled.
///
/// `enabled = false` spawns no thread and writes no bytes — the
/// no-op path costs one `Arc<AtomicBool>` allocation and nothing else.
pub struct ProgressLine {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl ProgressLine {
    /// Start a progress line on stderr with the production cadence
    /// (first draw after 250 ms, redrawn every 100 ms thereafter).
    /// `render` is called fresh on every redraw so the caller's
    /// counters are read live, not snapshotted at `start` time.
    ///
    /// When `enabled` is `false`, no thread is spawned and stderr is
    /// never touched — [`ProgressLine::finish`] (or dropping the
    /// returned handle) is then a no-op.
    #[must_use]
    pub fn start(enabled: bool, render: impl Fn() -> String + Send + 'static) -> Self {
        Self::start_with_writer(enabled, Box::new(std::io::stderr()), PRODUCTION_DELAY, render)
    }

    /// Test seam for [`ProgressLine::start`]: an explicit writer and
    /// initial delay instead of stderr and the production 250 ms, so
    /// unit tests can use an in-memory writer and a 0 ms delay.
    #[must_use]
    pub fn start_with_writer(
        enabled: bool,
        writer: Box<dyn Write + Send>,
        delay: Duration,
        render: impl Fn() -> String + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        if !enabled {
            return Self { stop, handle: None };
        }

        let thread_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || run_loop(writer, delay, &render, &thread_stop));
        Self { stop, handle: Some(handle) }
    }

    /// Stop the redraw thread and join it. The thread itself erases the
    /// line (a single `\r\x1b[2K`, with nothing after it) before
    /// exiting, but ONLY if it ever actually drew — a line that never
    /// got past its initial delay leaves stderr untouched.
    ///
    /// Consumes `self` so a caller cannot draw again after finishing;
    /// [`Drop`] performs the identical stop-and-join, so any path that
    /// returns early without calling this explicitly still leaves a
    /// clean line.
    pub fn finish(mut self) {
        self.stop_and_join();
    }

    /// Shared body of [`ProgressLine::finish`] and [`Drop::drop`].
    /// Idempotent: a second call (e.g. `drop` running right after an
    /// explicit `finish`) finds `handle` already taken and is a no-op.
    fn stop_and_join(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            // Best-effort: a panicked redraw thread has nothing left
            // for us to recover, and we are not going to propagate a
            // background-thread panic into the caller's own return
            // path (which may itself already be unwinding).
            let _ = handle.join();
        }
    }
}

impl Drop for ProgressLine {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

/// Body of the background thread spawned by
/// [`ProgressLine::start_with_writer`]. Waits `delay`, then redraws
/// `render()` every [`REDRAW_INTERVAL`] until `stop` is set, then
/// erases the line (only if at least one redraw happened) and returns.
fn run_loop(
    mut writer: Box<dyn Write + Send>,
    delay: Duration,
    render: &(dyn Fn() -> String + Send),
    stop: &Arc<AtomicBool>,
) {
    if !sleep_unless_stopped(delay, stop) {
        // Stopped during the initial delay: never drew, nothing to
        // erase.
        return;
    }

    // The loop body always runs at least once past this point, so by
    // the time control reaches the erase below, at least one draw has
    // already happened — no separate "did we draw" flag needed.
    loop {
        let text = render();
        let _ = write!(writer, "\r\x1b[2K{text}");
        let _ = writer.flush();
        if !sleep_unless_stopped(REDRAW_INTERVAL, stop) {
            break;
        }
    }

    let _ = write!(writer, "\r\x1b[2K");
    let _ = writer.flush();
}

/// Sleep for `duration` in [`STOP_POLL_INTERVAL`]-sized chunks so a
/// concurrent `stop` store is noticed promptly rather than only after
/// the full duration elapses. Returns `true` if `duration` elapsed with
/// `stop` never observed set; `false` the moment `stop` is seen (the
/// remainder of `duration` is abandoned).
fn sleep_unless_stopped(duration: Duration, stop: &Arc<AtomicBool>) -> bool {
    let mut remaining = duration;
    while remaining > Duration::ZERO {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let chunk = remaining.min(STOP_POLL_INTERVAL);
        thread::sleep(chunk);
        remaining -= chunk;
    }
    !stop.load(Ordering::Relaxed)
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// An in-memory `Write` sink the test keeps its own `Arc` clone of,
    /// so it can inspect the final bytes after the `ProgressLine` (and
    /// the `Box<dyn Write + Send>` it owns) have been dropped.
    #[derive(Clone, Default)]
    struct SharedBuf(Arc<Mutex<Vec<u8>>>);

    impl SharedBuf {
        fn snapshot(&self) -> Vec<u8> {
            self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
        }
    }

    impl Write for SharedBuf {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Poll `cond` for up to ~1s; avoids a fixed sleep racing the
    /// background thread on a slow CI box.
    fn wait_until(mut cond: impl FnMut() -> bool) {
        for _ in 0..200 {
            if cond() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(cond(), "condition never became true within ~1s");
    }

    #[test]
    fn enabled_with_zero_delay_draws_then_finish_leaves_clear_sequence_last() {
        let buf = SharedBuf::default();
        let progress =
            ProgressLine::start_with_writer(true, Box::new(buf.clone()), Duration::ZERO, || {
                "scanning: 1 dirs, 0 projects found".to_owned()
            });

        wait_until(|| buf.snapshot().windows(4).any(|w| w == b"scan"));

        progress.finish();

        let out = buf.snapshot();
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("scanning: 1 dirs, 0 projects found"), "must have drawn at least once: {text:?}");
        assert!(text.ends_with("\r\x1b[2K"), "must end with the clear sequence: {text:?}");
    }

    #[test]
    fn disabled_writes_nothing() {
        let buf = SharedBuf::default();
        let progress = ProgressLine::start_with_writer(
            false,
            Box::new(buf.clone()),
            Duration::ZERO,
            || "should never render".to_owned(),
        );

        // Give a (hypothetical, and here absent) thread every chance to
        // have written something before asserting silence.
        thread::sleep(Duration::from_millis(20));
        progress.finish();

        assert!(buf.snapshot().is_empty(), "disabled must write zero bytes to the writer");
    }

    #[test]
    fn dropping_without_finish_still_clears() {
        let buf = SharedBuf::default();
        {
            let progress = ProgressLine::start_with_writer(
                true,
                Box::new(buf.clone()),
                Duration::ZERO,
                || "scanning: 2 dirs, 1 projects found".to_owned(),
            );
            wait_until(|| buf.snapshot().windows(4).any(|w| w == b"scan"));
            drop(progress);
        }

        let out = buf.snapshot();
        let text = String::from_utf8_lossy(&out);
        assert!(text.ends_with("\r\x1b[2K"), "drop alone must still leave the clear sequence: {text:?}");
    }

    #[test]
    fn disabled_finish_returns_immediately_without_a_thread() {
        // No writer assertion here — this only pins that `finish()` on
        // a disabled line never blocks waiting for a thread that was
        // never spawned.
        let progress = ProgressLine::start_with_writer(
            false,
            Box::new(SharedBuf::default()),
            Duration::from_secs(9999),
            || "unused".to_owned(),
        );
        progress.finish();
    }
}
