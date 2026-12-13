//! Buffer search used by Find in terminal (Ctrl+Shift+F).

use regex::RegexBuilder;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FindOpts {
    pub case_sensitive: bool,
    pub regex: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindHit {
    pub row: usize,
    /// Column / char index in the line (ASCII-safe; matches ColorRun columns).
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindError {
    InvalidRegex,
}

/// Search each line independently. Empty needle yields no hits.
pub fn find_in_lines(
    lines: &[impl AsRef<str>],
    needle: &str,
    opts: FindOpts,
) -> Result<Vec<FindHit>, FindError> {
    let needle = needle.trim_end_matches('\0');
    if needle.is_empty() {
        return Ok(Vec::new());
    }

    if opts.regex {
        let re = RegexBuilder::new(needle)
            .case_insensitive(!opts.case_sensitive)
            .multi_line(false)
            .build()
            .map_err(|_| FindError::InvalidRegex)?;
        let mut hits = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            let text = line.as_ref();
            for m in re.find_iter(text) {
                let start = text[..m.start()].chars().count();
                let end = start + m.as_str().chars().count();
                if start < end {
                    hits.push(FindHit { row, start, end });
                }
            }
        }
        return Ok(hits);
    }

    Ok(find_literal(lines, needle, opts.case_sensitive))
}

fn find_literal(lines: &[impl AsRef<str>], needle: &str, case_sensitive: bool) -> Vec<FindHit> {
    let mut hits = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        let text = line.as_ref();
        if case_sensitive {
            for (byte_i, mat) in text.match_indices(needle) {
                let start = text[..byte_i].chars().count();
                let end = start + mat.chars().count();
                if start < end {
                    hits.push(FindHit { row, start, end });
                }
            }
        } else {
            let hay: String = text.chars().flat_map(char::to_lowercase).collect();
            let ned: String = needle.chars().flat_map(char::to_lowercase).collect();
            if ned.is_empty() {
                continue;
            }
            let mut from = 0usize;
            while let Some(byte_i) = hay[from..].find(&ned) {
                let abs = from + byte_i;
                let start = hay[..abs].chars().count();
                let end = start + ned.chars().count();
                if start < end {
                    hits.push(FindHit { row, start, end });
                }
                from = abs + ned.len().max(1);
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_case_insensitive() {
        let lines = ["Hello WORLD", "hello"];
        let hits = find_in_lines(&lines, "hello", FindOpts::default()).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(
            hits[0],
            FindHit {
                row: 0,
                start: 0,
                end: 5
            }
        );
        assert_eq!(
            hits[1],
            FindHit {
                row: 1,
                start: 0,
                end: 5
            }
        );
    }

    #[test]
    fn literal_case_sensitive() {
        let lines = ["Hello hello"];
        let hits = find_in_lines(
            &lines,
            "hello",
            FindOpts {
                case_sensitive: true,
                regex: false,
            },
        )
        .unwrap();
        assert_eq!(
            hits,
            vec![FindHit {
                row: 0,
                start: 6,
                end: 11
            }]
        );
    }

    #[test]
    fn regex_and_invalid() {
        let lines = ["abc123", "xyz"];
        let hits = find_in_lines(
            &lines,
            r"[0-9]+",
            FindOpts {
                case_sensitive: false,
                regex: true,
            },
        )
        .unwrap();
        assert_eq!(
            hits,
            vec![FindHit {
                row: 0,
                start: 3,
                end: 6
            }]
        );
        assert_eq!(
            find_in_lines(
                &lines,
                "[",
                FindOpts {
                    case_sensitive: false,
                    regex: true,
                },
            ),
            Err(FindError::InvalidRegex)
        );
    }

    #[test]
    fn empty_needle() {
        let lines = ["abc"];
        assert!(
            find_in_lines(&lines, "", FindOpts::default())
                .unwrap()
                .is_empty()
        );
    }
}
