//! Portable file names for generated content (docs/16 §5).
//!
//! World names, character names and report titles become file names on Windows, macOS
//! and Linux, so every one of them goes through [`sanitize_filename`].

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// Longest sanitized name, in Unicode scalar values (docs/16 §5).
pub const MAX_CHARS: usize = 80;
/// Longest sanitized name in UTF-8 bytes. Stays well under the 255-byte limit of common
/// file systems even after an extension is added (80 emoji would be 320 bytes).
pub const MAX_BYTES: usize = 200;
/// Returned when nothing usable is left after sanitizing.
pub const FALLBACK_NAME: &str = "unnamed";
/// Longest extension kept by [`unique_filename`].
const MAX_EXT_CHARS: usize = 16;
/// How many `-N` suffixes [`unique_filename`] tries before giving up.
const MAX_COLLISION_TRIES: u32 = 10_000;

/// Characters Windows forbids in names (plus `/`, forbidden everywhere).
fn is_illegal(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
}

fn trim_end_dots_spaces(s: &mut String) {
    let keep = s.trim_end_matches(['.', ' ']).len();
    s.truncate(keep);
}

/// Keep whole grapheme clusters while staying within `max_chars` and `max_bytes`.
fn truncate_graphemes(s: &mut String, max_chars: usize, max_bytes: usize) {
    let (mut chars, mut end) = (0usize, 0usize);
    for g in s.graphemes(true) {
        let n = g.chars().count();
        if chars + n > max_chars || end + g.len() > max_bytes {
            break;
        }
        chars += n;
        end += g.len();
    }
    s.truncate(end);
}

/// Is the part of `name` before its first dot a Windows device name?
///
/// Windows reserves `CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9` and `LPT1`-`LPT9`, in any
/// case, with or without an extension. Beyond docs/16 we also reserve `CONIN$`, `CONOUT$`
/// and the superscript digits `COM¹ COM² COM³ LPT¹ LPT² LPT³` that Windows treats alike.
pub fn is_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    const FIXED: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
    if FIXED.iter().any(|r| stem.eq_ignore_ascii_case(r)) {
        return true;
    }
    let mut chars = stem.chars();
    let (a, b, c, digit, rest) = (
        chars.next(),
        chars.next(),
        chars.next(),
        chars.next(),
        chars.next(),
    );
    let prefix: String = [a, b, c].into_iter().flatten().collect();
    let device = prefix.eq_ignore_ascii_case("com") || prefix.eq_ignore_ascii_case("lpt");
    device && rest.is_none() && matches!(digit, Some('1'..='9' | '¹' | '²' | '³'))
}

/// Turn arbitrary text into a name that is valid on Windows, macOS and Linux.
///
/// Steps, in order: NFC-normalize (macOS stores names decomposed); replace
/// `< > : " / \ | ? *` and control characters with `_`; strip trailing dots and spaces;
/// truncate to [`MAX_CHARS`] characters (and [`MAX_BYTES`] bytes) on a grapheme boundary;
/// prefix `_` to a Windows reserved name; fall back to `unnamed` if nothing is left.
///
/// This sanitizes a name *stem*; add the extension afterwards, or use [`unique_filename`].
/// Never panics, and the result is idempotent: `sanitize_filename(&sanitize_filename(x))`
/// equals `sanitize_filename(x)`.
#[must_use]
pub fn sanitize_filename(name: &str) -> String {
    let mut s: String = name
        .nfc()
        .map(|c| if is_illegal(c) { '_' } else { c })
        .collect();
    trim_end_dots_spaces(&mut s);
    truncate_graphemes(&mut s, MAX_CHARS, MAX_BYTES);
    // Truncation can expose new trailing dots or spaces.
    trim_end_dots_spaces(&mut s);
    if s.is_empty() {
        return FALLBACK_NAME.to_owned();
    }
    if is_reserved_name(&s) {
        // The prefix may push us over the limits; the result starts with `_`, so it is
        // no longer reserved however it is cut.
        s.insert(0, '_');
        truncate_graphemes(&mut s, MAX_CHARS, MAX_BYTES);
        trim_end_dots_spaces(&mut s);
    }
    s
}

/// Build `stem.ext`, or `stem-2.ext`, `stem-3.ext`... until `exists` says the name is free.
///
/// `stem` is sanitized first. `ext` is reduced to ASCII letters and digits (at most 16),
/// so pass it without the dot. The suffix is counted inside the 80-character limit, so
/// the stem part never exceeds it. `exists` is supplied by the caller (usually a file
/// system check), which keeps this crate free of IO. Returns `None` after 10,000 tries.
pub fn unique_filename(
    stem: &str,
    ext: &str,
    mut exists: impl FnMut(&str) -> bool,
) -> Option<String> {
    let base = sanitize_filename(stem);
    let ext: String = ext
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(MAX_EXT_CHARS)
        .collect();
    let join = |stem: &str| {
        if ext.is_empty() {
            stem.to_owned()
        } else {
            format!("{stem}.{ext}")
        }
    };

    let first = join(&base);
    if !exists(&first) {
        return Some(first);
    }
    for n in 2..=MAX_COLLISION_TRIES {
        let suffix = format!("-{n}");
        let mut stem = base.clone();
        truncate_graphemes(
            &mut stem,
            MAX_CHARS - suffix.len(),
            MAX_BYTES - suffix.len(),
        );
        // The suffix ends in a digit, so a truncated stem ending in a dot or space is fine.
        stem.push_str(&suffix);
        let candidate = join(&stem);
        if !exists(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn assert_valid(out: &str) {
        assert!(!out.is_empty(), "empty output");
        assert!(!is_reserved_name(out), "reserved: {out:?}");
        assert!(!out.chars().any(is_illegal), "illegal char in {out:?}");
        assert!(
            !out.ends_with('.') && !out.ends_with(' '),
            "bad ending: {out:?}"
        );
        assert!(out.chars().count() <= MAX_CHARS, "too many chars: {out:?}");
        assert!(out.len() <= MAX_BYTES, "too many bytes: {out:?}");
        assert!(out.nfc().eq(out.chars()), "not NFC: {out:?}");
    }

    #[test]
    fn replaces_illegal_characters() {
        assert_eq!(
            sanitize_filename("a<b>c:d\"e/f\\g|h?i*j"),
            "a_b_c_d_e_f_g_h_i_j"
        );
        assert_eq!(sanitize_filename("tab\there\nnul\0end"), "tab_here_nul_end");
        // The release checklist's awkward world name.
        assert_eq!(
            sanitize_filename("Tabudram: \"Dunes\" / \u{d8}?"),
            "Tabudram_ _Dunes_ _ \u{d8}_"
        );
    }

    #[test]
    fn normalizes_to_nfc() {
        // "e" + combining acute (as macOS stores it) becomes the single precomposed char.
        assert_eq!(sanitize_filename("cafe\u{301}"), "caf\u{e9}");
    }

    #[test]
    fn strips_trailing_dots_and_spaces() {
        assert_eq!(sanitize_filename("report. . "), "report");
        assert_eq!(sanitize_filename(" lead keeps"), " lead keeps");
        assert_eq!(sanitize_filename("a.b."), "a.b");
        assert_eq!(sanitize_filename("..."), FALLBACK_NAME);
        assert_eq!(sanitize_filename(""), FALLBACK_NAME);
        assert_eq!(sanitize_filename("   "), FALLBACK_NAME);
    }

    #[test]
    fn handles_reserved_names() {
        for name in [
            "CON",
            "con",
            "Prn",
            "AUX",
            "nul",
            "COM1",
            "com9",
            "LPT1",
            "lpt9",
            "CON.txt",
            "nul.tar.gz",
            "COM3.md",
            "CON .txt",
            "con ",
            "CONIN$",
            "COM\u{b9}",
            "lpt\u{b3}.log",
        ] {
            let out = sanitize_filename(name);
            assert!(out.starts_with('_'), "{name:?} -> {out:?}");
            assert_valid(&out);
        }
        for name in [
            "COM0",
            "COM10",
            "LPT",
            "CONSOLE",
            "console.txt",
            "xCON",
            "COMM1",
            "nulled",
            "a.CON",
        ] {
            assert_eq!(
                sanitize_filename(name),
                name,
                "{name:?} must not be touched"
            );
        }
    }

    #[test]
    fn truncates_on_grapheme_boundaries() {
        let long = "a".repeat(200);
        assert_eq!(sanitize_filename(&long).chars().count(), 80);
        // A family emoji is one grapheme of 7 chars / 25 bytes: never cut in the middle.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
        let out = sanitize_filename(&family.repeat(40));
        assert!(out.len() <= MAX_BYTES && out.chars().count() <= MAX_CHARS);
        assert_eq!(out.graphemes(true).count(), out.len() / family.len());
        assert!(
            out.chars().count().is_multiple_of(7),
            "split a grapheme: {out:?}"
        );
        // 'e' + 30 combining marks stays one (oversized) grapheme.
        let stacked = format!("e{}", "\u{301}\u{300}".repeat(15));
        let name = format!("{}{stacked}", "x".repeat(60));
        assert_eq!(
            sanitize_filename(&name),
            "x".repeat(60),
            "oversized last grapheme is dropped whole"
        );
    }

    #[test]
    fn truncation_exposing_trailing_space_is_restripped() {
        let name = format!("{}{}b", "a".repeat(70), " ".repeat(20));
        assert_eq!(sanitize_filename(&name), "a".repeat(70));
        let reserved_after_cut = format!("con{}x", " ".repeat(100));
        assert_valid(&sanitize_filename(&reserved_after_cut));
    }

    #[test]
    fn unique_filename_adds_numeric_suffixes() {
        let taken: BTreeSet<&str> = ["world.md", "world-2.md"].into_iter().collect();
        assert_eq!(
            unique_filename("world", "md", |n| taken.contains(n)).as_deref(),
            Some("world-3.md")
        );
        assert_eq!(
            unique_filename("fresh", "md", |_| false).as_deref(),
            Some("fresh.md")
        );
        assert_eq!(
            unique_filename("a:b", ".m/d", |_| false).as_deref(),
            Some("a_b.md")
        );
        assert_eq!(
            unique_filename("x", "", |n| n == "x").as_deref(),
            Some("x-2")
        );
        assert_eq!(unique_filename("x", "md", |_| true), None);
    }

    #[test]
    fn unique_filename_suffix_fits_inside_the_limit() {
        let stem = "a".repeat(200);
        let first = unique_filename(&stem, "md", |_| false).unwrap();
        assert_eq!(first.len(), 80 + 3);
        let second = unique_filename(&stem, "md", |n| n == first).unwrap();
        assert_eq!(second, format!("{}-2.md", "a".repeat(78)));
    }

    fn name_strategy() -> impl Strategy<Value = String> {
        prop_oneof![
            any::<String>(),
            "[<>:\"/\\\\|?*. \\x00-\\x1f\u{e9}\u{301}a-zA-Z0-9_-]{0,120}",
            "(?i:con|prn|aux|nul|com[1-9\u{b9}\u{b2}\u{b3}]|lpt[1-9]|conin\\$)[ .]{0,3}(\\.[a-z]{0,3})?[ .]{0,3}",
            prop::collection::vec(any::<char>(), 0..200).prop_map(|v| v.into_iter().collect()),
            "[ae\u{301}\u{300}\u{200d}\u{1F468}\u{1F469} .]{0,150}",
        ]
    }

    proptest! {
        #[test]
        fn output_is_always_a_valid_name(name in name_strategy()) {
            assert_valid(&sanitize_filename(&name));
        }

        #[test]
        fn sanitizing_is_idempotent(name in name_strategy()) {
            let once = sanitize_filename(&name);
            prop_assert_eq!(sanitize_filename(&once), once);
        }

        #[test]
        fn clean_short_names_are_unchanged(name in "[A-Za-z0-9_-][A-Za-z0-9 _-]{0,40}[A-Za-z0-9_-]") {
            prop_assume!(!is_reserved_name(&name));
            prop_assert_eq!(sanitize_filename(&name), name);
        }

        #[test]
        fn unique_filename_is_valid_and_free(name in name_strategy(), ext in "[a-z.]{0,6}", taken in 0u32..40) {
            let base = unique_filename(&name, &ext, |_| false).unwrap();
            let mut used: BTreeSet<String> = BTreeSet::new();
            let mut last = base;
            for _ in 0..taken {
                used.insert(last.clone());
                last = unique_filename(&name, &ext, |n| used.contains(n)).unwrap();
                prop_assert!(!used.contains(&last));
            }
            let clean_ext: String = ext.chars().filter(char::is_ascii_alphanumeric).collect();
            let stem = if clean_ext.is_empty() {
                last.as_str()
            } else {
                last.strip_suffix(&format!(".{clean_ext}")).unwrap_or("")
            };
            prop_assert!(!stem.is_empty());
            prop_assert!(stem.chars().count() <= MAX_CHARS);
            prop_assert!(!stem.ends_with(['.', ' ']));
            prop_assert!(!last.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']));
            prop_assert!(!is_reserved_name(&last));
        }
    }
}
