//! Did an item survive compaction? Compares an item with the compact summary.
//!
//! - `kept`: the item's words appear in the summary in order, ignoring case,
//!   spacing and punctuation.
//! - `summarised`: every distinctive token (one with a digit, `/`, `.`, `_`
//!   or `-` inside it, such as a path, hash or version) is in the summary,
//!   and either the item's tag (such as `[c1]`) is there or at least 60% of
//!   its significant words are.
//! - `dropped`: anything else. A blurred hash or path counts as dropped.

use crate::receipt::SurvivalStatus;

pub struct Verdict {
    pub status: SurvivalStatus,
    /// For `summarised`: the summary sentence that best matches the item.
    pub matched: Option<String>,
}

/// Lowercase words of letters and digits, joined by single spaces.
pub fn normalise(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.extend(c.to_lowercase());
        } else {
            gap = true;
        }
    }
    out
}

const STOP: &[&str] = &[
    "that",
    "this",
    "with",
    "from",
    "have",
    "will",
    "into",
    "they",
    "them",
    "then",
    "than",
    "when",
    "what",
    "which",
    "there",
    "their",
    "were",
    "been",
    "being",
    "also",
    "only",
    "just",
    "does",
    "must",
    "never",
    "always",
    "dont",
    "should",
    "would",
    "could",
    "about",
    "because",
    "constraint",
    "decision",
    "rejected",
];

fn significant(norm: &str) -> Vec<&str> {
    norm.split(' ')
        .filter(|w| w.chars().count() >= 4 && !STOP.contains(w))
        .collect()
}

/// Tokens a summary must not blur: paths, hashes, versions, numbers.
pub fn distinctive(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| {
            let inner = w.len() > 2
                && w[1..w.len() - 1]
                    .chars()
                    .any(|c| matches!(c, '/' | '.' | '_' | '-'));
            let digit = w.chars().any(|c| c.is_ascii_digit());
            w.chars().count() >= 3 && (inner || digit)
        })
        .collect()
}

pub fn check(item: &str, tag: &str, summary: &str) -> Verdict {
    let norm_item = normalise(item);
    let norm_summary = normalise(summary);
    if !norm_item.is_empty() && contains_words(&norm_summary, &norm_item) {
        return Verdict {
            status: SurvivalStatus::Kept,
            matched: None,
        };
    }
    let lower_summary = summary.to_lowercase();
    let exact_tokens = distinctive(item)
        .iter()
        .all(|t| lower_summary.contains(t.as_str()));
    let words = significant(&norm_item);
    let present = words
        .iter()
        .filter(|w| contains_words(&norm_summary, w))
        .count();
    let ratio = if words.is_empty() {
        0.0
    } else {
        present as f64 / words.len() as f64
    };
    let tagged = !tag.is_empty() && summary.contains(tag);
    if exact_tokens && (tagged || ratio >= 0.6) {
        return Verdict {
            status: SurvivalStatus::Summarised,
            matched: Some(best_sentence(summary, tag, &words)),
        };
    }
    Verdict {
        status: SurvivalStatus::Dropped,
        matched: None,
    }
}

/// Whether `needle` occurs in `hay` on word boundaries (both normalised).
fn contains_words(hay: &str, needle: &str) -> bool {
    let padded = format!(" {hay} ");
    padded.contains(&format!(" {needle} "))
}

/// The summary's sentences that mention the item, in order, joined.
fn best_sentence(summary: &str, tag: &str, words: &[&str]) -> String {
    let matching: Vec<&str> = sentences(summary)
        .into_iter()
        .filter(|s| {
            let norm = normalise(s);
            (!tag.is_empty() && s.contains(tag)) || words.iter().any(|w| contains_words(&norm, w))
        })
        .collect();
    let text = if matching.is_empty() {
        summary.trim().to_string()
    } else {
        matching.join(" ")
    };
    crate::transcript::cut(&text, 300)
}

/// Splits at line breaks, `;`, and a `.`, `!` or `?` followed by a space,
/// so paths such as `src/auth.rs` stay whole.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        let end = match b {
            b'\n' | b';' => true,
            b'.' | b'!' | b'?' => bytes.get(i + 1).map_or(true, |n| n.is_ascii_whitespace()),
            _ => false,
        };
        if end {
            out.push(text[start..=i].trim());
            start = i + 1;
        }
    }
    out.push(text[start..].trim());
    out.retain(|s| !s.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = "Do not touch src/auth.rs; the test login_flow_42 is flaky";

    #[test]
    fn kept_when_words_appear_in_order() {
        let v = check(
            ITEM,
            "[c1]",
            "Notes: do NOT touch src/auth.rs -- the test login_flow_42 is flaky.",
        );
        assert_eq!(v.status, SurvivalStatus::Kept);
    }

    #[test]
    fn summarised_when_tokens_exact_and_most_words_present() {
        let v = check(
            ITEM,
            "[c1]",
            "Earlier: src/auth.rs must stay untouched. login_flow_42 is a flaky test.",
        );
        assert_eq!(v.status, SurvivalStatus::Summarised);
        assert!(v.matched.unwrap().contains("auth"));
    }

    #[test]
    fn dropped_when_a_path_is_blurred() {
        let v = check(
            ITEM,
            "[c1]",
            "[c1] Avoid touching the auth module; one login test is flaky.",
        );
        assert_eq!(v.status, SurvivalStatus::Dropped);
    }

    #[test]
    fn dropped_when_absent() {
        let v = check(ITEM, "[c1]", "We fixed the build and added a parser.");
        assert_eq!(v.status, SurvivalStatus::Dropped);
    }

    #[test]
    fn normalise_and_tokens() {
        assert_eq!(normalise("  Don't -- touch X.rs!"), "don t touch x rs");
        assert_eq!(distinctive(ITEM), ["src/auth.rs", "login_flow_42"]);
    }
}
