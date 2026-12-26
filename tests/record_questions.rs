//! A rule of the analysis may ask what a node hands over only after the node was judged
//! (REQ-CG-0050), and a question that comes too early panics. An accepted program shows this in
//! any build; a rejected one shows it only where the fault stands between the question and the
//! judgement. This test breaks every accepted program of the repository that stands in one file,
//! in one place at a time, and asks for an answer of the analysis: a program is accepted or gets
//! a diagnostic, and the compiler never fails.

use std::collections::BTreeSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use actus::lexer::{Token, TokenKind, scan};
use actus::parser::parse;
use actus::semantic::analyze;

/// The files of `directory` with the extension `extension`, in the order of their paths.
fn files(directory: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).expect("the directory is readable") {
        let path = entry.expect("the entry is readable").path();
        if path.is_dir() {
            found.extend(files(&path, extension));
        } else if path.extension().is_some_and(|found| found == extension) {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// The programs that the page `text` writes as ones that compile.
fn programs_of_page(text: &str) -> Vec<String> {
    let fences = text.split("```actus compiles\n").skip(1);
    fences.filter_map(|rest| Some(rest.split_once("```")?.0.to_owned())).collect()
}

/// The accepted programs of the repository that stand in one file, each once.
fn accepted_programs() -> Vec<Vec<Token>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: PathBuf| fs::read_to_string(path).expect("the file is readable");
    let sources = ["examples", "benchmarks", "tests/fixtures"];
    let sources = sources.into_iter().flat_map(|directory| files(&root.join(directory), "act"));
    let pages = files(&root.join("docs"), "md").into_iter().map(read);
    let programs = sources.map(read).chain(pages.flat_map(|page| programs_of_page(&page)));
    let accepted =
        |tokens: &Vec<Token>| parse(tokens.clone()).is_ok_and(|program| analyze(&program).is_ok());
    let scanned = programs.collect::<BTreeSet<_>>().into_iter().map(|program| scan(&program));
    let scanned = scanned.filter(|(_, errors)| errors.is_empty()).map(|(tokens, _)| tokens);
    scanned.filter(accepted).collect()
}

/// `tokens` with `kind` in the place of the token at `place`.
fn replaced(tokens: &[Token], place: usize, kind: TokenKind) -> Vec<Token> {
    let mut broken = tokens.to_vec();
    broken[place].kind = kind;
    broken
}

/// `tokens` without the argument, the parameter or the field whose label is at `label`, with the
/// comma after it. `None` when no label of a list stands there.
fn without_labelled(tokens: &[Token], label: usize) -> Option<Vec<Token>> {
    let kind = |place: usize| tokens.get(place).map(|token| &token.kind);
    let opens = [TokenKind::LeftParen, TokenKind::LeftBrace, TokenKind::LeftBracket];
    let closes = [TokenKind::RightParen, TokenKind::RightBrace, TokenKind::RightBracket];
    let is_label = matches!(kind(label), Some(TokenKind::Identifier(_)))
        && kind(label + 1) == Some(&TokenKind::Colon)
        && matches!(kind(label.checked_sub(1)?), Some(TokenKind::LeftParen | TokenKind::Comma));
    if !is_label {
        return None;
    }
    let mut depth = 0;
    let mut end = label;
    loop {
        let token = kind(end)?;
        if depth == 0 && (*token == TokenKind::Comma || closes.contains(token)) {
            let comma = usize::from(*token == TokenKind::Comma);
            return Some([&tokens[..label], &tokens[end + comma..]].concat());
        }
        depth += usize::from(opens.contains(token));
        depth -= usize::from(closes.contains(token));
        end += 1;
    }
}

/// Analyses every program that `break_at` makes of the accepted ones by a change at one token, and
/// names the ones that the compiler fails on.
fn assert_answered(break_at: impl Fn(&[Token], usize) -> Option<Vec<Token>>) {
    let programs = accepted_programs();
    assert!(programs.len() > 300, "{} programs", programs.len());
    let (mut rejected, mut failed) = (0_usize, Vec::new());
    for tokens in &programs {
        for place in 0..tokens.len() {
            let Some(broken) = break_at(tokens, place) else { continue };
            let Ok(program) = parse(broken) else { continue };
            match catch_unwind(AssertUnwindSafe(|| analyze(&program).is_err())) {
                Ok(is_rejected) => rejected += usize::from(is_rejected),
                Err(_) => failed.push(format!("token {place} of {:?}", tokens[0])),
            }
        }
    }
    assert!(failed.is_empty(), "{} programs, the first: {:?}", failed.len(), failed[0]);
    assert!(rejected > 500, "{rejected} programs were rejected");
}

/// REQ-CG-0050, REQ-CG-0079
#[test]
fn a_program_with_a_name_that_nothing_has_is_answered() {
    assert_answered(|tokens, place| match tokens[place].kind {
        TokenKind::Identifier(_) => {
            Some(replaced(tokens, place, TokenKind::Identifier("absent".to_owned())))
        }
        _ => None,
    });
}

/// REQ-CG-0050, REQ-CG-0079
#[test]
fn a_program_with_a_value_of_another_type_is_answered() {
    let number = || TokenKind::Integer { value: "7".to_owned(), suffix: None };
    assert_answered(|tokens, place| match tokens[place].kind {
        TokenKind::Integer { .. } => {
            Some(replaced(tokens, place, TokenKind::StringLiteral("text".to_owned())))
        }
        TokenKind::True
        | TokenKind::False
        | TokenKind::FloatLiteral { .. }
        | TokenKind::StringLiteral(_)
        | TokenKind::Identifier(_) => Some(replaced(tokens, place, number())),
        _ => None,
    });
}

/// REQ-CG-0050, REQ-CG-0079
#[test]
fn a_program_with_a_missing_participant_is_answered() {
    assert_answered(without_labelled);
}
