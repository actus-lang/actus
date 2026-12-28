use crate::diagnostics::DiagnosticCode;
use crate::lexer::{LexError, LexErrorKind};
use crate::parser::{ParseError, ParseErrorKind, ReturnSyntaxFault};
use crate::semantic::SemanticError;

use super::codes::{lex_code, parse_code, semantic_code, semantic_message};
use super::token_names::describe_token;
use super::{Diagnostic, DiagnosticPhase, DiagnosticSeverity};
use crate::diagnostics::DiagnosticRelatedLocation;

/// Converts a lexical failure into the stable diagnostic model.
pub fn lex_diagnostic(error: &LexError) -> Diagnostic {
    Diagnostic::error(lex_code(error).as_str(), error.span, lex_message(error))
        .with_phase(DiagnosticPhase::Lexical)
}

/// Converts a parser failure into the stable diagnostic model.
pub fn parse_diagnostic(error: &ParseError) -> Diagnostic {
    let code = match error.kind {
        ParseErrorKind::UnexpectedToken { found: crate::lexer::TokenKind::Eof, .. }
        | ParseErrorKind::UnexpectedEndOfInput { .. } => {
            DiagnosticCode::PARSE_UNEXPECTED_END_OF_INPUT.as_str()
        }
        _ => parse_code(error.code).as_str(),
    };
    let diagnostic = Diagnostic::error(code, error.span, parse_message(error))
        .with_phase(DiagnosticPhase::Parser);
    match &error.kind {
        ParseErrorKind::UnexpectedEndOfInput { expected }
        | ParseErrorKind::UnexpectedToken { expected, found: crate::lexer::TokenKind::Eof } => {
            diagnostic
                .with_explanation("the source ends before the parser can complete this construct")
                .with_suggestion(format!("complete the declaration with {expected}"))
        }
        _ => diagnostic,
    }
}

/// Converts a semantic failure into the stable diagnostic model.
pub fn semantic_diagnostic(error: &SemanticError) -> Diagnostic {
    let message = with_own_types_bare(&semantic_message(&error.kind));
    let diagnostic = Diagnostic::error(semantic_code(&error.kind), error.span, message)
        .with_phase(DiagnosticPhase::Semantic);
    match &error.kind {
        // Both performances are in one file: the first is shown where it is.
        crate::semantic::SemanticErrorKind::DuplicatePerformance(duplicate)
            if duplicate.first_module.is_none() && duplicate.second_module.is_none() =>
        {
            diagnostic.with_related_location(DiagnosticRelatedLocation::new(
                None,
                duplicate.first_span,
                "first performance is here",
            ))
        }
        // A view in a field escapes (E1018): where its origin begins and where it ends.
        crate::semantic::SemanticErrorKind::EscapingFieldView(escape) => {
            escaping_view_diagnostic(diagnostic, escape)
        }
        // A drop contract that starts itself again (E1157): what it does instead.
        crate::semantic::SemanticErrorKind::ReenteredDropContract(type_name, _) => diagnostic
            .with_suggestion(with_own_types_bare(&format!(
                "release what the contract is responsible for in place, through `self`; do not \
                 build, copy or hand on another `{type_name}`"
            ))),
        // A fresh owner in an `abs` field, payload or element (E1160): the owner it needs.
        crate::semantic::SemanticErrorKind::FreshOwnerInViewField(_) => diagnostic.with_suggestion(
            "bind the value to an `erg` binding first and let the holder observe that \
                 binding, for example `erg buffer = make(); erg held = Held { b: buffer };`",
        ),
        // A part of a value that ends with the statement (E1010, E1160): the owner it needs.
        crate::semantic::SemanticErrorKind::PartOfUnheldValue(_) => diagnostic.with_suggestion(
            "bind the value to an `erg` binding first and observe its part, for example \
                 `erg shelf = make(); abs note = ref shelf.note;`",
        ),
        crate::semantic::SemanticErrorKind::Boxed(error) => boxed_diagnostic(diagnostic, error),
        crate::semantic::SemanticErrorKind::ZeroedElements(error) => {
            let part = zeroed_part_name(error.part);
            diagnostic.with_suggestion(format!(
                "let each element hold an `Option` of the {part}: every element starts as `None`"
            ))
        }
        _ => diagnostic,
    }
}

/// Shows where the origin of a view that escapes in a field begins and where it ends.
fn escaping_view_diagnostic(
    diagnostic: Diagnostic,
    escape: &crate::semantic::EscapingFieldView,
) -> Diagnostic {
    let (origin, made) = if escape.is_temporary() {
        ("the temporary value".to_owned(), "is made")
    } else {
        (format!("`{}`", escape.origin), "is declared")
    };
    let shown = |span, text| DiagnosticRelatedLocation::new(None, span, text);
    diagnostic
        .with_related_location(shown(escape.origin_span, format!("{origin} {made} here")))
        .with_related_location(shown(escape.scope_end, format!("{origin} ends here")))
}

fn zeroed_part_name(part: crate::semantic::ZeroedPart) -> &'static str {
    match part {
        crate::semantic::ZeroedPart::View => "view",
        crate::semantic::ZeroedPart::Box => "box",
        crate::semantic::ZeroedPart::Arena => "arena",
    }
}

/// What a rejected form of `Boxed[T]` or `box` is written as instead.
fn boxed_diagnostic(diagnostic: Diagnostic, error: &crate::semantic::BoxedFormError) -> Diagnostic {
    match error {
        crate::semantic::BoxedFormError::ArgumentNotInPlace { .. } => diagnostic.with_suggestion(
            "write the value as a literal in the call and hand its owners over inside it, for \
             example `box(value: dat Page { bytes: Array[u8, 70000](), title: title, })`",
        ),
        crate::semantic::BoxedFormError::ViewContents { .. }
        | crate::semantic::BoxedFormError::DropContract { .. }
        | crate::semantic::BoxedFormError::HoldsItself { .. } => diagnostic,
    }
}

/// REQ-TYPE-0026: `text` with each type of the program named as the program writes it.
fn with_own_types_bare(text: &str) -> String {
    text.replace(&format!("{}::", crate::modules::ROOT_MODULE_PATH), "")
}

pub fn render_lex_error(source: &str, error: &LexError) -> String {
    render_diagnostic(source, &lex_diagnostic(error))
}

pub fn render_parse_error(source: &str, error: &ParseError) -> String {
    render_diagnostic(source, &parse_diagnostic(error))
}

pub fn render_semantic_error(source: &str, error: &SemanticError) -> String {
    render_diagnostic(source, &semantic_diagnostic(error))
}

/// Renders a semantic error that is met after validation, where no source is
/// at hand, as `error[E####]: message`, never as Debug output.
pub fn render_unlocated_semantic_error(error: &SemanticError) -> String {
    render_unlocated_diagnostic(&semantic_diagnostic(error))
}

/// Renders one diagnostic for the terminal while preserving its stable code
/// and source location.
pub fn render_diagnostic(source: &str, diagnostic: &Diagnostic) -> String {
    let (line, column) = line_column(source, diagnostic.span().start);
    let severity = severity_name(diagnostic.severity());
    let head =
        format!("{severity}[{}] at {line}:{column}: {}", diagnostic.code(), diagnostic.message());
    with_explanation_and_suggestion(head, diagnostic)
}

/// Renders a diagnostic that has no source location, such as a toolchain or
/// environment failure, or a finding about a whole file: `error[E####]: message`.
///
/// It is the same line as [`render_diagnostic`] without the ` at line:column`
/// part, so a reader finds the severity, the code and the message in the same
/// place whether or not the diagnostic points into a file. The caller puts the
/// path in front when the diagnostic belongs to a file.
pub fn render_unlocated_diagnostic(diagnostic: &Diagnostic) -> String {
    let severity = severity_name(diagnostic.severity());
    let head = format!("{severity}[{}]: {}", diagnostic.code(), diagnostic.message());
    with_explanation_and_suggestion(head, diagnostic)
}

fn with_explanation_and_suggestion(mut rendered: String, diagnostic: &Diagnostic) -> String {
    if let Some(explanation) = diagnostic.explanation() {
        rendered.push_str(&format!("; note: {explanation}"));
    }
    if let Some(suggestion) = diagnostic.suggestion() {
        rendered.push_str(&format!("; help: {suggestion}"));
    }
    rendered
}

/// Renders one diagnostic with optional ANSI severity coloring.
///
/// When `enabled` is false, the result is byte-for-byte identical to the
/// plain renderer. Only the severity label and code receive presentation
/// coloring; the diagnostic content, including its note and help text,
/// remains unchanged.
pub fn render_colored_diagnostic(source: &str, diagnostic: &Diagnostic, enabled: bool) -> String {
    if !enabled {
        return render_diagnostic(source, diagnostic);
    }
    let (line, column) = line_column(source, diagnostic.span().start);
    let severity = severity_name(diagnostic.severity());
    let color = severity_color(diagnostic.severity());
    let head = format!(
        "{color}{severity}[{}]\x1b[0m at {line}:{column}: {}",
        diagnostic.code(),
        diagnostic.message()
    );
    with_explanation_and_suggestion(head, diagnostic)
}

fn severity_name(severity: DiagnosticSeverity) -> &'static str {
    match severity {
        DiagnosticSeverity::Error => "error",
        DiagnosticSeverity::Warning => "warning",
    }
}

fn severity_color(severity: DiagnosticSeverity) -> &'static str {
    match severity {
        DiagnosticSeverity::Error => "\x1b[31m",
        DiagnosticSeverity::Warning => "\x1b[33m",
    }
}

fn lex_message(error: &LexError) -> String {
    match &error.kind {
        LexErrorKind::UnexpectedCharacter(character) => {
            format!("unexpected character `{character}`")
        }
        LexErrorKind::UnterminatedString => "unterminated string literal".to_owned(),
        LexErrorKind::UnterminatedDocString => "unterminated docstring literal".to_owned(),
        LexErrorKind::InvalidIntegerType(text) => {
            format!("invalid integer type `{text}`; expected `u1..u128` or `i1..i128`")
        }
        LexErrorKind::InvalidFloatType(text) => {
            format!("invalid float type `{text}`; expected `f32` or `f64`")
        }
        LexErrorKind::InvalidHexLiteral(text) => format!("invalid hexadecimal literal `{text}`"),
        LexErrorKind::NulStringEscape(text) => format!(
            "invalid string escape `{text}`: a string literal cannot hold the NUL character, because a `String` ends at its first NUL byte"
        ),
        LexErrorKind::NulStringCharacter => "invalid string literal: a string literal cannot hold the NUL character, because a `String` ends at its first NUL byte".to_owned(),
        LexErrorKind::InvalidStringEscape(text) => format!(
            "invalid string escape `{text}`; the valid escapes are `\\n`, `\\t`, `\\r`, `\\\\`, `\\\"` and `\\u{{H...}}` with 1 to 6 hexadecimal digits that name a Unicode scalar value"
        ),
    }
}

/// Message for a verb body that ends in a value without `return`; it shows the fix.
const VALUE_WITHOUT_RETURN_MESSAGE: &str = "expected `;` after this expression; a verb returns a value with `return`, as in `return <expression>;`";

/// REQ-OWN-0108: message for a `return` without a value in a verb that returns a value.
const RETURN_WITHOUT_VALUE_MESSAGE: &str = "`return` without a value; write the value this verb hands to its caller, as in `return <expression>;`";

/// REQ-OWN-0107: message for a `return` in a verb that returns nothing.
pub(super) const RETURN_WITHOUT_RESULT_MESSAGE: &str = "this verb hands nothing to its caller, so it has no `return`; it ends at the end of its body: remove the `return` and choose what runs with `if` and `else`";

/// What the author writes instead, for each fault in the way a verb hands its value over.
fn return_syntax_message(fault: ReturnSyntaxFault) -> &'static str {
    match fault {
        ReturnSyntaxFault::ValueWithoutReturn => VALUE_WITHOUT_RETURN_MESSAGE,
        ReturnSyntaxFault::ReturnWithoutValue => RETURN_WITHOUT_VALUE_MESSAGE,
        ReturnSyntaxFault::ReturnWithoutResult => RETURN_WITHOUT_RESULT_MESSAGE,
    }
}

/// The loop forms Actus has, named for a keyword it does not (`while`).
fn foreign_loop_message(name: &str) -> String {
    format!(
        "`{name}` is not an Actus keyword or loop form; write `loop {{ ... }}` and leave it with `break`, or use `for erg index in start..end {{ ... }}` or `repeat erg index in start .. end {{ ... }}`"
    )
}

fn parse_message(error: &ParseError) -> String {
    match &error.kind {
        ParseErrorKind::UnexpectedToken { expected, found } => {
            format!("expected {expected}, found {}", describe_token(found))
        }
        ParseErrorKind::UnexpectedEndOfInput { expected } => {
            format!("expected {expected}, found end of input")
        }
        ParseErrorKind::DuplicateName { kind, name } => format!("duplicate {kind} `{name}`"),
        ParseErrorKind::UnknownKeyword { name } => format!("unknown keyword `{name}`"),
        ParseErrorKind::ForeignLoopKeyword { name } => foreign_loop_message(name),
        ParseErrorKind::UnknownMetadata { name } => format!("unknown metadata attribute `{name}`"),
        ParseErrorKind::UnsupportedTargetPlatform { name } => {
            unsupported_message("target platform", name)
        }
        ParseErrorKind::UnsupportedCapability { name } => unsupported_message("capability", name),
        ParseErrorKind::UnknownIntrinsic { name } => unknown_intrinsic_message(name),
        ParseErrorKind::IntrinsicVerbBody { name } => intrinsic_body_message(name),
        ParseErrorKind::LanguageTypeParameter { name } => language_type_parameter_message(name),
        ParseErrorKind::UnsupportedRepresentation { name } => {
            unsupported_message("representation", name)
        }
        ParseErrorKind::ConflictingTargetPlatforms { first, second } => {
            format!("conflicting target platforms `{first}` and `{second}`")
        }
        ParseErrorKind::MetadataTargetNotAllowed => {
            "this metadata cannot be attached to the selected declaration".to_owned()
        }
        ParseErrorKind::MetadataFileScopeNotAllowed => {
            "file-scoped limitless metadata must appear once at the start of the file".to_owned()
        }
        ParseErrorKind::UnsupportedLimitlessScope { name } => limitless_scope_message(name),
        ParseErrorKind::DuplicateMetadata { name } => {
            format!("duplicate metadata attribute `{name}`")
        }
        ParseErrorKind::FaultRequiresTest => {
            "fault metadata requires `meta test` on the same declaration".to_owned()
        }
        ParseErrorKind::TestMetadataRequiresVerb => {
            "test metadata can only be attached to an ordinary verb".to_owned()
        }
        ParseErrorKind::MustUseRequiresReturn => {
            "must-use metadata can only be attached to a verb with a return value".to_owned()
        }
        ParseErrorKind::UnsupportedEffect { name } => unsupported_message("effect", name),
        ParseErrorKind::InvalidBoundedLimit { reason } => {
            format!("invalid bounded execution limit: {reason}")
        }
        ParseErrorKind::InvalidStackLimit { reason } => invalid_stack_limit_message(reason),
        ParseErrorKind::MalformedVerbContract { reason } => {
            format!("malformed verb contract: {reason}")
        }
        ParseErrorKind::OpenImportRequiresBlock => {
            "`open` imports are only allowed inside an `import { ... };` block".to_owned()
        }
        ParseErrorKind::Return(fault) => return_syntax_message(*fault).to_owned(),
    }
}

/// The type parameter `name` has the name of a type of the language.
fn language_type_parameter_message(name: &str) -> String {
    format!(
        "a type parameter cannot have the name `{name}`, which names a type of the language; give the parameter another name"
    )
}

fn limitless_scope_message(name: &str) -> String {
    format!("unsupported limitless scope `{name}`; expected `verb` or `file`")
}

fn unsupported_message(what: &str, name: &str) -> String {
    format!("unsupported {what} `{name}`")
}

fn unknown_intrinsic_message(name: &str) -> String {
    format!("unknown intrinsic `{name}`: the language performs no action of that name")
}

fn intrinsic_body_message(name: &str) -> String {
    format!(
        "the intrinsic verb `{name}` has a body: the language performs an intrinsic, so its \
         declaration ends with `;`"
    )
}

fn invalid_stack_limit_message(reason: &str) -> String {
    format!("invalid stack limit: {reason}")
}

pub(crate) fn line_column(source: &str, byte_offset: usize) -> (usize, usize) {
    let offset = byte_offset.min(source.len());
    let prefix = &source[..offset];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix.rsplit('\n').next().map_or(1, |line| line.chars().count() + 1);
    (line, column)
}
