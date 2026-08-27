//! Exit-code assertion helpers shared across the integration-test suite.
//!
//! `umbod`'s exit code is decided by `main::format_error`, which walks the
//! returned [`anyhow::Error`] chain for a [`UmbodError`] via
//! `downcast_ref` and falls back to `E_INTERNAL`/15 when it finds none.
//! Every helper below reproduces exactly that lookup, then asserts both
//! the variant AND the numeric exit code.
//!
//! Asserting the number as well as the variant is deliberate: the number
//! is the part of the contract scripts branch on (`docs/cli.md` §3), so a
//! variant-only assertion would not catch a renumbering in
//! `src/ux/error.rs`. The pair of assertions is what makes these helpers
//! a contract test rather than a type test.
//!
//! These were previously duplicated per test binary — `expect_refused`
//! existed in both `cmd_state_transitions.rs` and `worklog_inplace.rs`,
//! and the two copies had already drifted: the `worklog_inplace` copy
//! asserted only the variant and omitted the exit code entirely. The
//! shared version below keeps the stronger form, so relocating it
//! strengthens `worklog_inplace`'s assertions in place.
//!
//! Note there is deliberately NO `expect_internal` helper. Asserting
//! exit 15 would pin the generic fallback that the v0.9.2 campaign exists
//! to remove from user-facing paths, and every such assertion would have
//! to be deleted again as sites get typed.

use umbod::ux::error::UmbodError;

/// Recover the [`UmbodError`] that `format_error` would find, or panic
/// with the full error text.
///
/// Kept private: callers should assert a specific variant through one of
/// the `expect_*` helpers rather than matching by hand, so that the
/// exit-code assertion is never accidentally skipped.
fn expect_umbod_error(err: &anyhow::Error) -> &UmbodError {
    err.chain()
        .find_map(|e| e.downcast_ref::<UmbodError>())
        .unwrap_or_else(|| panic!("expected UmbodError in chain, got: {err}"))
}

/// Assert the chain carries [`UmbodError::Refused`] and exits 7 (`E_REFUSED`).
pub fn expect_refused(err: &anyhow::Error) -> &UmbodError {
    let e = expect_umbod_error(err);
    assert!(
        matches!(e, UmbodError::Refused(_)),
        "expected UmbodError::Refused, got variant: {e:?}"
    );
    assert_eq!(e.exit_code(), 7, "E_REFUSED must exit 7");
    e
}

/// Assert the chain carries [`UmbodError::NotFound`] and exits 4 (`E_NOTFOUND`).
pub fn expect_not_found(err: &anyhow::Error) -> &UmbodError {
    let e = expect_umbod_error(err);
    assert!(
        matches!(e, UmbodError::NotFound(_)),
        "expected UmbodError::NotFound, got variant: {e:?}"
    );
    assert_eq!(e.exit_code(), 4, "E_NOTFOUND must exit 4");
    e
}

/// Assert the chain carries [`UmbodError::InvalidArgument`] and exits 8 (`E_ARGUMENT`).
///
/// Distinct from clap's own usage-error exit 2: clap short-circuits before
/// any handler runs, so a clap rejection never produces a `UmbodError` and
/// cannot be asserted with this helper.
pub fn expect_invalid_argument(err: &anyhow::Error) -> &UmbodError {
    let e = expect_umbod_error(err);
    assert!(
        matches!(e, UmbodError::InvalidArgument(_)),
        "expected UmbodError::InvalidArgument, got variant: {e:?}"
    );
    assert_eq!(e.exit_code(), 8, "E_ARGUMENT must exit 8");
    e
}

/// Assert the chain carries [`UmbodError::SchemaInvalid`] and exits 2 (`E_SCHEMA`).
///
/// Reachable on the STATUS read paths only once the exhaustive
/// `From<StatusError> for UmbodError` conversion lands: before it, a
/// malformed `STATUS.md` fell through to `E_INTERNAL`/15.
pub fn expect_schema_invalid(err: &anyhow::Error) -> &UmbodError {
    let e = expect_umbod_error(err);
    assert!(
        matches!(e, UmbodError::SchemaInvalid(_)),
        "expected UmbodError::SchemaInvalid, got variant: {e:?}"
    );
    assert_eq!(e.exit_code(), 2, "E_SCHEMA must exit 2");
    e
}
