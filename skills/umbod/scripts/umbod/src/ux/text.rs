//! Shared text-formatting helpers used across the `ux` module tree.
//!
//! [`truncate_cell`] is the single implementation of the canon's
//! ellipsis-truncation rule
//! (`__canons__/wkas-output-ux/00-guidelines_v0.md` lines 179-180): ASCII
//! `"..."` only — the Unicode `…` is a retired glyph and must never be
//! emitted — appended after cutting the plain text down to `cap - 3`
//! characters, degrading gracefully (no ellipsis) when the cap itself is
//! too small to fit one.
//!
//! Both [`crate::ux::render::human`]'s table renderer (per-column width
//! caps) and [`crate::ux::json`]'s mutation-summary composition (the
//! human-mode `details` cap) call this one function, so the truncation
//! rule cannot drift into two competing implementations.

/// Truncate `plain` to at most `cap` characters, appending an ASCII
/// `"..."` ellipsis (three periods — never the Unicode `…`, which is
/// retired per the canon glyph set) when truncation actually occurs.
///
/// UTF-8 safe: works in `chars()` units, so multi-byte characters are
/// never split mid-codepoint.
///
/// If `cap <= 3` there is no room for the ellipsis; degrade gracefully
/// by taking exactly `cap` characters with no suffix.
pub(crate) fn truncate_cell(plain: &str, cap: usize) -> String {
    let char_count = plain.chars().count();
    if char_count <= cap {
        return plain.to_owned();
    }
    if cap <= 3 {
        return plain.chars().take(cap).collect();
    }
    let mut truncated: String = plain.chars().take(cap - 3).collect();
    truncated.push_str("...");
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    // ------------------------------------------------------------------
    // truncate_cell
    // ------------------------------------------------------------------

    #[test]
    fn truncate_cell_leaves_short_strings_untouched() {
        assert_eq!(truncate_cell("short", 10), "short");
    }

    #[test]
    fn truncate_cell_leaves_exact_length_untouched() {
        assert_eq!(truncate_cell("exactly10!", 10), "exactly10!");
    }

    #[test]
    fn truncate_cell_appends_ascii_ellipsis_not_unicode() {
        let out = truncate_cell("this is a very long prompt string", 10);
        assert_eq!(out, "this is...");
        assert!(out.contains("..."), "must use ASCII three-period ellipsis");
        assert!(!out.contains('…'), "must never use the Unicode ellipsis glyph");
    }

    #[test]
    fn truncate_cell_is_utf8_safe() {
        // Multi-byte characters must not be split mid-codepoint.
        let out = truncate_cell("日本語のプロンプトです", 5);
        assert_eq!(out.chars().count(), 5);
        assert!(out.ends_with("..."));
    }

    #[test]
    fn truncate_cell_degrades_gracefully_when_cap_leaves_no_room_for_ellipsis() {
        assert_eq!(truncate_cell("abcdef", 3), "abc");
        assert_eq!(truncate_cell("abcdef", 0), "");
    }
}
