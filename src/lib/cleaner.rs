// Copyright (C) 2016-2020 Élisabeth HENRY.
//
// This file is part of Crowbook.
//
// Crowbook is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published
// by the Free Software Foundation, either version 2.1 of the License, or
// (at your option) any later version.
//
// Crowbook is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with Crowbook.  If not, see <http://www.gnu.org/licenses/>.

//! This module contains the `Cleaner` traits and various implementations of it.

use crate::token::Token;
use crowbook_text_processing::clean;
use crowbook_text_processing::FrenchFormatter;
use std::borrow::Cow;

/// Contains cleaning parameters
pub struct CleanerParams {
    pub smart_quotes: bool,
    pub ligature_guillemets: bool,
    pub ligature_dashes: bool,
}

/// Trait for cleaning a string.
///
/// This trait must be called for text that is e.g. in a paragraph, a title,
/// NOT for code blocks, hyperlinks and so on!
pub trait Cleaner: Sync {
    /// Cleans a string. The default implementation is to remove multiple consecutive whitespaces
    ///
    /// # Arguments
    ///
    /// * `str`: the string that must be cleaned
    fn clean<'a>(&self, str: Cow<'a, str>) -> Cow<'a, str> {
        str
    }

    /// Clean matching delimiters split from the text by inline emphasis.
    fn quoted_emphasis<'a>(&self, tokens: &'a [Token]) -> Cow<'a, [Token]> {
        Cow::Borrowed(tokens)
    }
}

/// Cleaner implementation that does nothing
pub struct Off;
impl Cleaner for Off {}

/// Default implementation of cleaner trait.
///
/// Only removes unnecessary whitespaces.
pub struct Default {
    params: CleanerParams,
}

impl Default {
    /// New Default cleaner
    pub fn new(params: CleanerParams) -> Default {
        Default { params }
    }
}

impl Cleaner for Default {
    /// Remove unnecessary whitespaces
    fn clean<'a>(&self, input: Cow<'a, str>) -> Cow<'a, str> {
        let mut s = clean::whitespaces(input);
        if self.params.smart_quotes {
            s = clean::quotes(s);
        }
        if self.params.ligature_dashes {
            s = clean::dashes(s);
        }
        if self.params.ligature_guillemets {
            s = clean::guillemets(s);
        }
        s
    }

    fn quoted_emphasis<'a>(&self, tokens: &'a [Token]) -> Cow<'a, [Token]> {
        let mut result = Cow::Borrowed(tokens);
        if !self.params.smart_quotes {
            return result;
        }
        for (i, window) in tokens.windows(3).enumerate() {
            let [Token::Str(left), Token::Emphasis(span) | Token::Strong(span), Token::Str(right)] = window
            else {
                continue;
            };
            let Some(mark @ ('"' | '\'')) = left.chars().next_back() else {
                continue;
            };
            // A single mark between two inline nodes is not an unambiguous
            // delimiter for either one; its other neighbour is outside this window.
            if !right.starts_with(mark)
                || (left.len() == 1 && i > 0)
                || (right.len() == 1 && i + 3 < tokens.len())
            {
                continue;
            }

            // Use the same quote and apostrophe rules as unformatted prose. Only
            // transfer the two delimiters, never replace the original inline tree.
            let mut plain = left.clone();
            if !append_emphasis_text(span, &mut plain) {
                continue;
            }
            let open = left.chars().count() - 1;
            let close = plain.chars().count();
            plain.push_str(right);
            let smart = clean::quotes(plain);
            let mut chars = smart.chars();
            let (opening, closing) = match mark {
                '"' => ('“', '”'),
                _ => ('‘', '’'),
            };
            if chars.nth(open) == Some(opening) && chars.nth(close - open - 1) == Some(closing) {
                let out = result.to_mut();
                if let Token::Str(left) = &mut out[i] {
                    left.pop();
                    left.push(opening);
                }
                if let Token::Str(right) = &mut out[i + 2] {
                    right.replace_range(..1, &closing.to_string());
                }
            }
        }
        result
    }
}

// Non-prose inline elements (e.g. code and link destinations) are not
// input to the quote cleaner.
fn append_emphasis_text(tokens: &[Token], text: &mut String) -> bool {
    tokens.iter().all(|token| match token {
        Token::Str(s) => {
            text.push_str(s);
            true
        }
        Token::Emphasis(inner) | Token::Strong(inner) => append_emphasis_text(inner, text),
        _ => false,
    })
}

/// Implementation for french 'cleaning'
///
/// This implementation replaces spaces before some characters (e.g. `?` or `;`)
/// with non-breaking spaces
pub struct French {
    formatter: FrenchFormatter,
    params: CleanerParams,
}

impl French {
    /// Creates a new french cleaner
    pub fn new(params: CleanerParams) -> French {
        let mut this = French {
            formatter: FrenchFormatter::new(),
            params,
        };
        this.formatter.typographic_quotes(this.params.smart_quotes);
        this.formatter.ligature_dashes(this.params.ligature_dashes);
        this.formatter
            .ligature_guillemets(this.params.ligature_guillemets);
        this
    }
}

impl Cleaner for French {
    /// Puts non breaking spaces before/after `:`, `;`, `?`, `!`, `«`, `»`, `—`
    fn clean<'a>(&self, s: Cow<'a, str>) -> Cow<'a, str> {
        self.formatter.format(s)
    }
}
