// SPDX-License-Identifier: GPL-3.0-or-later

//! Page ranges as written by the user, such as "1-7, 9, 23-40".

use std::fmt;

use crate::i18n::{gettext_f, ngettext_f};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageRange {
    pub first: u32,
    pub last: u32,
}

impl PageRange {
    pub fn len(self) -> u32 {
        self.last - self.first + 1
    }
}

impl fmt::Display for PageRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.first == self.last {
            write!(f, "{}", self.first)
        } else {
            write!(f, "{}-{}", self.first, self.last)
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum RangeError {
    Invalid(String),
    Reversed(String),
    Repeated(PageRange),
    OutOfBounds { range: PageRange, pages: u32 },
}

impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(text) => f.write_str(&gettext_f(
                "“{text}” is not a page range",
                &[("text", text)],
            )),
            Self::Reversed(text) => f.write_str(&gettext_f(
                "“{text}” ends before it starts",
                &[("text", text)],
            )),
            Self::Repeated(range) => f.write_str(&gettext_f(
                "“{range}” is repeated",
                &[("range", &range.to_string())],
            )),
            Self::OutOfBounds { range, pages } => f.write_str(&ngettext_f(
                "“{range}” is outside the document, which has {count} page",
                "“{range}” is outside the document, which has {count} pages",
                *pages,
                &[("range", &range.to_string())],
            )),
        }
    }
}

/// Parses ranges separated by commas. Empty ones are ignored, so that a
/// trailing comma is not an error while typing.
pub fn parse(text: &str, pages: u32) -> Result<Vec<PageRange>, RangeError> {
    let mut ranges = Vec::new();
    for part in text.split([',', ';']).map(str::trim) {
        if part.is_empty() {
            continue;
        }
        let range = parse_one(part)?;
        if range.first == 0 || range.last > pages {
            return Err(RangeError::OutOfBounds { range, pages });
        }
        // Each range becomes a file named after it.
        if ranges.contains(&range) {
            return Err(RangeError::Repeated(range));
        }
        ranges.push(range);
    }
    Ok(ranges)
}

fn parse_one(text: &str) -> Result<PageRange, RangeError> {
    let number = |number: &str| {
        let number = number.trim();
        // `parse` would also accept a sign.
        if !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(RangeError::Invalid(text.to_owned()));
        }
        number
            .parse::<u32>()
            .map_err(|_| RangeError::Invalid(text.to_owned()))
    };

    // Also accept the en dash, which is the correct one for ranges.
    let (first, last) = text.split_once(['-', '–']).unwrap_or((text, text));
    let (first, last) = (number(first)?, number(last)?);
    if first > last {
        return Err(RangeError::Reversed(text.to_owned()));
    }
    Ok(PageRange { first, last })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(text: &str) -> String {
        let ranges = parse(text, 40).unwrap();
        let ranges: Vec<_> = ranges.iter().map(ToString::to_string).collect();
        ranges.join(" ")
    }

    #[test]
    fn parses_ranges() {
        assert_eq!(written("1-7, 9-10, 23-40"), "1-7 9-10 23-40");
        assert_eq!(written(" 5 ;3 – 4,, 8-8, "), "5 3-4 8");
        assert_eq!(written(""), "");
        // Overlapping ranges are allowed.
        assert_eq!(written("1-5,3-8"), "1-5 3-8");
    }

    #[test]
    fn rejects_mistakes() {
        let error = |text| parse(text, 40).unwrap_err();
        for text in ["a", "1-", "-3", "1-2-3", "+1", "1 2", "99999999999"] {
            assert_eq!(error(text), RangeError::Invalid(text.into()));
        }
        assert_eq!(error("7-1"), RangeError::Reversed("7-1".into()));
        assert!(matches!(error("1-2, 1-2"), RangeError::Repeated(_)));
        assert!(matches!(error("0-2"), RangeError::OutOfBounds { .. }));
        assert!(matches!(error("38-41"), RangeError::OutOfBounds { .. }));
    }
}
