//! String literal escapes (ADR-0137, bug #169): each escape decodes to its bytes, an invalid
//! escape is E0028 over the escape sequence only, and a docstring stays raw text.

use actus::lexer::{LexErrorKind, SourceSpan, Token, TokenKind, scan};

/// The decoded value of the only string literal in `source`; the scan must be clean.
fn decoded(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors for {source:?}: {errors:?}");
    match tokens.as_slice() {
        [Token { kind: TokenKind::StringLiteral(value), .. }, _end] => value.clone(),
        other => panic!("expected one string literal for {source:?}, got {other:?}"),
    }
}

/// The text and span of the only invalid escape in `source`.
fn rejected_escape(source: &str) -> (String, SourceSpan) {
    let (_, errors) = scan(source);
    match errors.as_slice() {
        [error] => match &error.kind {
            LexErrorKind::InvalidStringEscape(text) => (text.clone(), error.span),
            other => panic!("expected an invalid escape for {source:?}, got {other:?}"),
        },
        other => panic!("expected one error for {source:?}, got {other:?}"),
    }
}

/// REQ-LEX-0001, BUG-0169
#[test]
fn each_simple_escape_decodes_to_its_character() {
    assert_eq!(decoded(r#""a\nb""#), "a\nb");
    assert_eq!(decoded(r#""a\tb""#), "a\tb");
    assert_eq!(decoded(r#""a\rb""#), "a\rb");
    assert_eq!(decoded(r#""a\\b""#), "a\\b");
    assert_eq!(decoded(r#""a\"b""#), "a\"b");
}

/// REQ-LEX-0001, BUG-0169
#[test]
fn a_literal_without_a_backslash_is_unchanged() {
    assert_eq!(decoded("\"plain text, 100% # not a comment\""), "plain text, 100% # not a comment");
    assert_eq!(decoded("\"\""), "");
    assert_eq!(decoded("\"é😀\""), "é😀");
}

/// REQ-LEX-0001, BUG-0169
#[test]
fn an_escaped_backslash_before_a_quote_does_not_hide_the_quote() {
    assert_eq!(decoded(r#""a\\""#), "a\\");
}

/// REQ-LEX-0001, BUG-0169
#[test]
fn an_escaped_quote_does_not_end_the_literal() {
    let (tokens, errors) = scan(r#"verb f() { "a\"b" ; }"#);
    assert!(errors.is_empty(), "{errors:?}");
    let literal = tokens
        .iter()
        .find(|token| matches!(token.kind, TokenKind::StringLiteral(_)))
        .expect("a string literal");
    assert_eq!(literal.kind, TokenKind::StringLiteral("a\"b".to_owned()));
    assert_eq!(literal.span, SourceSpan::new(11, 17));
    assert!(tokens.iter().any(|token| token.kind == TokenKind::Semicolon));
}

/// REQ-LEX-0002, BUG-0169
#[test]
fn a_unicode_escape_decodes_to_the_scalar_value() {
    assert_eq!(decoded(r#""\u{41}""#), "A");
    assert_eq!(decoded(r#""\u{e9}""#), "é");
    assert_eq!(decoded(r#""\u{E9}""#), "é");
    assert_eq!(decoded(r#""\u{1F600}""#), "😀");
    assert_eq!(decoded(r#""\u{10FFFF}""#), "\u{10FFFF}");
    assert_eq!(decoded(r#""\u{000041}""#), "A");
}

/// REQ-LEX-0002, BUG-0169
#[test]
fn a_unicode_escape_is_stored_as_its_utf8_bytes() {
    assert_eq!(decoded(r#""\u{1F600}""#).as_bytes(), [0xF0, 0x9F, 0x98, 0x80]);
    assert_eq!(decoded(r#""\u{e9}""#).as_bytes(), [0xC3, 0xA9]);
}

/// The only error of `source`, which must be a NUL escape, with its span.
fn rejected_nul(source: &str) -> (String, SourceSpan) {
    let (_, errors) = scan(source);
    match errors.as_slice() {
        [error] => match &error.kind {
            LexErrorKind::NulStringEscape(text) => (text.clone(), error.span),
            other => panic!("expected a NUL escape for {source:?}, got {other:?}"),
        },
        other => panic!("expected one error for {source:?}, got {other:?}"),
    }
}

/// REQ-LEX-0008, BUG-0169
#[test]
fn a_nul_escape_is_rejected_over_the_escape_only() {
    assert_eq!(rejected_nul(r#""a\0b""#), ("\\0".to_owned(), SourceSpan::new(2, 4)));
}

/// REQ-LEX-0008, BUG-0169
#[test]
fn a_unicode_escape_of_nul_is_rejected_with_any_number_of_zeros() {
    assert_eq!(rejected_nul(r#""\u{0}""#), ("\\u{0}".to_owned(), SourceSpan::new(1, 6)));
    assert_eq!(rejected_nul(r#""\u{000000}""#).0, "\\u{000000}");
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn an_unknown_escape_is_rejected_over_the_escape_only() {
    assert_eq!(rejected_escape(r#""ab\qcd""#), ("\\q".to_owned(), SourceSpan::new(3, 5)));
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn an_unknown_escape_of_a_multibyte_character_is_reported_whole() {
    assert_eq!(rejected_escape("\"\\é\""), ("\\é".to_owned(), SourceSpan::new(1, 4)));
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn an_empty_unicode_escape_is_rejected() {
    assert_eq!(rejected_escape(r#""\u{}""#), ("\\u{}".to_owned(), SourceSpan::new(1, 5)));
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_unicode_escape_of_seven_digits_is_rejected() {
    assert_eq!(
        rejected_escape(r#""\u{1234567}""#),
        ("\\u{1234567}".to_owned(), SourceSpan::new(1, 12))
    );
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_unicode_escape_of_a_surrogate_is_rejected() {
    assert_eq!(rejected_escape(r#""\u{D800}""#), ("\\u{D800}".to_owned(), SourceSpan::new(1, 9)));
    assert_eq!(rejected_escape(r#""\u{DFFF}""#).0, "\\u{DFFF}");
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_unicode_escape_above_the_last_scalar_value_is_rejected() {
    assert_eq!(
        rejected_escape(r#""\u{110000}""#),
        ("\\u{110000}".to_owned(), SourceSpan::new(1, 11))
    );
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_unicode_escape_with_a_character_that_is_not_hexadecimal_is_rejected() {
    assert_eq!(rejected_escape(r#""\u{12G4}""#), ("\\u{12G4}".to_owned(), SourceSpan::new(1, 9)));
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn an_unterminated_unicode_escape_is_rejected_before_the_closing_quote() {
    let (tokens, errors) = scan(r#""\u{12""#);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].kind, LexErrorKind::InvalidStringEscape("\\u{12".to_owned()));
    assert_eq!(errors[0].span, SourceSpan::new(1, 6));
    assert!(
        tokens.iter().any(|token| matches!(token.kind, TokenKind::StringLiteral(_))),
        "the literal still ends at its closing quote: {tokens:?}"
    );
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_unicode_escape_without_braces_is_rejected_over_the_two_characters() {
    assert_eq!(rejected_escape(r#""\u41""#), ("\\u".to_owned(), SourceSpan::new(1, 3)));
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_backslash_before_the_closing_quote_leaves_the_literal_unterminated() {
    let (_, errors) = scan(r#""abc\""#);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].kind, LexErrorKind::UnterminatedString);
    assert_eq!(errors[0].span, SourceSpan::new(0, 6));
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_backslash_at_the_end_of_the_file_leaves_the_literal_unterminated() {
    let (_, errors) = scan("\"abc\\");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].kind, LexErrorKind::UnterminatedString);
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn a_backslash_at_the_end_of_the_line_leaves_the_literal_unterminated() {
    let (_, errors) = scan("\"abc\\\nnext");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].kind, LexErrorKind::UnterminatedString);
}

/// REQ-LEX-0003, BUG-0169
#[test]
fn every_invalid_escape_of_a_literal_is_reported_and_scanning_goes_on() {
    let (tokens, errors) = scan(r#"("\q" "\x") 1@"#);
    let texts: Vec<_> = errors
        .iter()
        .filter_map(|error| match &error.kind {
            LexErrorKind::InvalidStringEscape(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["\\q", "\\x"]);
    assert!(errors.iter().any(|error| error.kind == LexErrorKind::UnexpectedCharacter('@')));
    assert!(tokens.iter().any(|token| matches!(token.kind, TokenKind::Integer { .. })));
}

/// REQ-LEX-0004, BUG-0169
#[test]
fn a_docstring_keeps_its_backslashes_as_raw_text() {
    let (tokens, errors) = scan("\"\"\"\nOne \\n two \\q \\u{} \\\\ \\\"\n\"\"\"");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(tokens[0].kind, TokenKind::DocString("One \\n two \\q \\u{} \\\\ \\\"".to_owned()));
}

/// REQ-LEX-0006, BUG-0169
#[test]
fn the_span_of_a_literal_covers_the_source_spelling() {
    let (tokens, errors) = scan(r#""a\u{1F600}\n" x"#);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(tokens[0].span, SourceSpan::new(0, 14));
    assert_eq!(tokens[1].span, SourceSpan::new(15, 16));
}

/// REQ-LEX-0008, BUG-0174
#[test]
fn a_raw_nul_in_a_string_literal_is_rejected_over_the_character_only() {
    let (_, errors) = scan("\"a\0b\"");
    match errors.as_slice() {
        [error] => {
            assert_eq!(error.kind, LexErrorKind::NulStringCharacter);
            assert_eq!(error.span, SourceSpan::new(2, 3));
        }
        other => panic!("expected one NUL error, got {other:?}"),
    }
}

/// REQ-LEX-0008, BUG-0174
#[test]
fn a_raw_nul_after_an_escape_has_its_own_span() {
    let (_, errors) = scan("\"\\n\0\"");
    match errors.as_slice() {
        [error] => {
            assert_eq!(error.kind, LexErrorKind::NulStringCharacter);
            assert_eq!(error.span, SourceSpan::new(3, 4));
        }
        other => panic!("expected one NUL error, got {other:?}"),
    }
}
