//! A fund's name as stored: short enough to sit in a table beside its ticker.

use anyhow::{Result, ensure};

/// The longest name, in characters.
pub const MAX_NAME: usize = 40;

/// Trimmed, with each run of whitespace a single space; `None` when blank.
/// Over [`MAX_NAME`] is an error.
pub fn normalize(raw: &str) -> Result<Option<String>> {
    let name = collapsed(raw);
    let len = name.chars().count();
    ensure!(
        len <= MAX_NAME,
        "a name is at most {MAX_NAME} characters, not {len}"
    );
    Ok((!name.is_empty()).then_some(name))
}

/// As [`normalize`], but a name too long is cut after the last whole word that
/// fits, or inside its first word when not even that does.
pub fn shortened(raw: &str) -> Option<String> {
    let name = collapsed(raw);
    let Some((end, next)) = name.char_indices().nth(MAX_NAME) else {
        return (!name.is_empty()).then_some(name);
    };
    let fits = &name[..end];
    let cut = if next == ' ' {
        fits
    } else {
        fits.rsplit_once(' ').map_or(fits, |(words, _)| words)
    };
    Some(cut.to_string())
}

fn collapsed(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_trimmed_and_its_whitespace_collapsed() {
        assert_eq!(
            normalize("  US   total market ").unwrap().as_deref(),
            Some("US total market")
        );
    }

    #[test]
    fn a_blank_name_is_none() {
        assert_eq!(normalize("  ").unwrap(), None);
        assert_eq!(shortened("  "), None);
    }

    #[test]
    fn a_typed_name_is_limited_by_characters_not_bytes() {
        let longest = "é".repeat(MAX_NAME);
        assert_eq!(normalize(&longest).unwrap(), Some(longest));
        assert!(normalize(&"é".repeat(MAX_NAME + 1)).is_err());
    }

    #[test]
    fn a_long_name_is_shortened_to_the_whole_words_that_fit() {
        let words = ["abcdefg"; 8];
        assert_eq!(shortened(&words.join(" ")), Some(words[..5].join(" ")));
    }

    #[test]
    fn a_name_that_fits_is_not_shortened() {
        assert_eq!(
            shortened(" Target  date 2045").as_deref(),
            Some("Target date 2045")
        );
    }

    #[test]
    fn a_single_word_too_long_is_cut_at_the_limit() {
        assert_eq!(
            shortened(&"é".repeat(MAX_NAME + 1)),
            Some("é".repeat(MAX_NAME))
        );
    }
}
