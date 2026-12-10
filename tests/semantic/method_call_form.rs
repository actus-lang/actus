//! The method spelling `receiver.verb(...)` does not call a verb (ADR-0134): it is rejected
//! with `E1152`, and the receiver follows the argument rules in the one form.

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    DottedCallRewrite, SemanticError, SemanticErrorKind, SemanticModel, analyze,
};

fn analyze_source(source: &str) -> Result<SemanticModel, SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

fn code_of(source: &str) -> String {
    let error = analyze_source(source).expect_err("the program must be rejected");
    actus::diagnostics::semantic_diagnostic(&error).code().to_owned()
}

/// The rewrite that the error of the method spelling carries.
fn rewrite_of(source: &str) -> DottedCallRewrite {
    let error = analyze_source(source).expect_err("the method spelling must be rejected");
    match error.kind {
        SemanticErrorKind::DottedCallForm { rewrite: Some(rewrite), .. } => rewrite,
        other => panic!("expected E1152 with a rewrite, found {other:?}"),
    }
}

const VERBS: &str = "struct C { n: Int, } \
verb bump(ins self: C) -> Int { self.n = self.n + 1; return self.n; } \
verb peek(abs self: C) -> Int { return self.n; } \
verb eat(dat self: C) -> Int { return self.n; } ";

const PERFORMED: &str = "struct File { value: Int, } \
role Writer { verb write(abs self: Self) -> Int; } \
perform Writer for File { verb write(abs self: File) -> Int { return self.value; } } ";

const BUMPER: &str = "struct C { n: Int, } \
role Bumper { verb bump(ins self: Self) -> Int; } \
perform Bumper for C { verb bump(ins self: C) -> Int { self.n = self.n + 1; return self.n; } } ";

/// REQ-DIAG-0013, REQ-OWN-0079
#[test]
fn rejects_the_method_spelling_of_a_plain_verb() {
    let source = format!("{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return c.bump(); }}");
    assert_eq!(code_of(&source), "E1152");
}

/// REQ-DIAG-0013, REQ-OWN-0079
#[test]
fn rejects_the_method_spelling_of_a_perform_method() {
    let source = format!(
        "{PERFORMED}verb main() -> Int {{ erg source = File {{ value: 1, }}; abs file = ref source; return file.write(); }}"
    );
    assert_eq!(code_of(&source), "E1152");
}

/// REQ-DIAG-0013, REQ-OWN-0079
#[test]
fn rejects_the_method_spelling_on_a_generic_receiver() {
    let source = format!(
        "{BUMPER}verb twice[B: Bumper](ins item: B) -> Int {{ return item.bump(); }} \
         verb main() -> Int {{ erg c = C {{ n: 1, }}; return twice(item: ins c); }}"
    );
    assert_eq!(code_of(&source), "E1152");
}

/// REQ-DIAG-0013, REQ-OWN-0079
#[test]
fn rejects_the_method_spelling_on_a_dynamic_receiver() {
    let source = format!(
        "{PERFORMED}verb send(abs writer: dynamic Writer) -> Int {{ return writer.write(); }} verb main() {{ }}"
    );
    assert_eq!(code_of(&source), "E1152");
}

/// REQ-DIAG-0013, REQ-OWN-0079
#[test]
fn rejects_the_method_spelling_of_the_arena_intrinsic() {
    let source = "struct Node { value: Int, } verb main() -> Int { erg arena: Arena[64] = Arena[64](); erg node = arena.place(value: Node { value: 1, }); return node.value; }";
    assert_eq!(code_of(source), "E1152");
}

/// REQ-DIAG-0013, REQ-OWN-0079
#[test]
fn rejects_the_method_spelling_of_the_buffer_view_intrinsic() {
    let source = "verb head(abs input: Buffer) -> abs Buffer { return input.raw_slice(0, 1); } verb main() { }";
    assert_eq!(code_of(source), "E1152");
}

/// REQ-OWN-0079
#[test]
fn a_dot_still_reads_a_field_and_names_an_enum_constructor() {
    let source = "enum Mode { Idle, Busy { code: Int }, } struct P { x: Int, } \
        verb main() -> Int { erg p = P { x: 1, }; erg mode = Mode.Busy(code: 2); erg idle = Mode.Idle; erg o = Option[Int].Some(1); drop(o); return p.x; }";
    analyze_source(source).expect("field reads and enum constructors are not calls");
}

/// REQ-DIAG-0013
#[test]
fn the_rewrite_of_an_ins_receiver_is_safe() {
    let source = format!("{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return c.bump(); }}");
    let rewrite = rewrite_of(&source);
    assert_eq!(rewrite.receiver_label, "self");
    assert_eq!(rewrite.role, Some(actus::ast::Role::Ins));
    assert!(rewrite.safe);
}

/// REQ-DIAG-0013
#[test]
fn the_rewrite_of_a_dat_receiver_is_safe_and_a_fresh_value_needs_no_role() {
    let owned = format!("{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return c.eat(); }}");
    let rewrite = rewrite_of(&owned);
    assert_eq!(rewrite.role, Some(actus::ast::Role::Dat));
    assert!(rewrite.safe);
    let fresh = format!(
        "{VERBS}verb make() -> C {{ return C {{ n: 1, }}; }} verb main() -> Int {{ return make().eat(); }}"
    );
    let rewrite = rewrite_of(&fresh);
    assert_eq!(rewrite.role, None);
    assert!(rewrite.safe);
}

/// REQ-DIAG-0013
#[test]
fn the_rewrite_of_an_abs_view_receiver_is_safe() {
    let source = format!(
        "{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; abs view = ref c; return view.peek(); }}"
    );
    let rewrite = rewrite_of(&source);
    assert_eq!(rewrite.role, Some(actus::ast::Role::Abs));
    assert!(rewrite.safe);
}

/// REQ-DIAG-0013
#[test]
fn the_rewrite_of_an_abs_owner_receiver_needs_review() {
    let source = format!("{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return c.peek(); }}");
    let rewrite = rewrite_of(&source);
    assert_eq!(rewrite.role, Some(actus::ast::Role::Abs));
    assert!(!rewrite.safe);
}

/// REQ-DIAG-0013
#[test]
fn the_rewrite_of_an_ambiguous_name_needs_review() {
    let source = format!(
        "{BUMPER}verb bump(ins self: C) -> Int {{ return 0; }} verb main() -> Int {{ erg c = C {{ n: 1, }}; return c.bump(); }}"
    );
    let rewrite = rewrite_of(&source);
    assert!(!rewrite.safe);
}

/// REQ-DIAG-0013
#[test]
fn the_rewrite_of_the_intrinsics_names_their_parameters() {
    let place = rewrite_of(
        "struct Node { value: Int, } verb main() -> Int { erg arena: Arena[64] = Arena[64](); erg node = arena.place(value: Node { value: 1, }); return 0; }",
    );
    assert_eq!(place.receiver_label, "arena");
    assert_eq!(place.role, Some(actus::ast::Role::Ins));
    assert_eq!(place.parameters, ["value"]);
    assert!(place.safe);
    let slice = rewrite_of(
        "verb head(abs input: Buffer) -> abs Buffer { return input.raw_slice(0, 1); } verb main() { }",
    );
    assert_eq!(slice.receiver_label, "buffer");
    assert_eq!(slice.role, Some(actus::ast::Role::Abs));
    assert_eq!(slice.parameters, ["start", "length"]);
}

/// REQ-OWN-0080
#[test]
fn the_receiver_of_a_dat_parameter_is_written_with_its_role() {
    let omitted =
        format!("{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return eat(self: c); }}");
    assert_eq!(code_of(&omitted), "E1016");
    let written =
        format!("{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return eat(self: dat c); }}");
    analyze_source(&written).expect("the written role is the same rule as for every argument");
}

/// REQ-OWN-0080
#[test]
fn the_receiver_of_an_erg_parameter_is_written_with_its_role() {
    let source = "struct C { n: Int, } verb take(erg self: C) -> Int { return self.n; } ";
    let omitted =
        format!("{source}verb main() -> Int {{ erg c = C {{ n: 1, }}; return take(self: c); }}");
    assert_eq!(code_of(&omitted), "E1016");
    let written = format!(
        "{source}verb main() -> Int {{ erg c = C {{ n: 1, }}; return take(self: erg c); }}"
    );
    analyze_source(&written).expect("the written role is the same rule as for every argument");
}

/// REQ-OWN-0080, REQ-OWN-0089
#[test]
fn the_receiver_of_an_ins_parameter_and_an_abs_view_are_written() {
    let omitted =
        format!("{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return bump(self: c); }}");
    assert_eq!(code_of(&omitted), "E1016");
    let view = format!(
        "{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; abs view = ref c; return peek(self: view); }}"
    );
    assert_eq!(code_of(&view), "E1016", "a view of a participant is not inferred");
    let written = format!(
        "{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; abs view = ref c; return peek(self: abs view); }}"
    );
    analyze_source(&written).expect("an abs view writes its role, as every participant");
    let owner =
        format!("{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return peek(self: c); }}");
    assert_eq!(code_of(&owner), "E1016");
}

/// BUG-0165, REQ-DIAG-0013
#[test]
fn the_method_spelling_with_named_arguments_of_a_performed_method_is_rejected() {
    let source = "struct C { n: Int, } \
        role Pairer { verb two(ins self: Self, erg a: Int, erg b: Int) -> Int; } \
        perform Pairer for C { verb two(ins self: C, erg a: Int, erg b: Int) -> Int { return a * 100 + b + self.n; } } \
        verb main() -> Int { erg c = C { n: 1, }; return c.two(b: 2, a: 3); }";
    assert_eq!(code_of(source), "E1152");
    let rewrite = rewrite_of(source);
    assert_eq!(rewrite.parameters, ["a", "b"]);
    assert!(rewrite.safe);
}

/// The error of `source` as `E1152` carries, with the text the call spans.
fn dotted_call_error_text(source: &str) -> (String, String) {
    let error = analyze_source(source).expect_err("the method spelling must be rejected");
    assert!(matches!(error.kind, SemanticErrorKind::DottedCallForm { .. }), "{error:?}");
    (
        actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
        source[error.span.start..error.span.end].to_owned(),
    )
}

/// REQ-TYPE-0016
#[test]
fn the_analysis_stops_at_the_method_spelling_before_it_reads_the_arguments() {
    let source = format!(
        "{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; return c.bump(extra: nope); }}"
    );
    let (code, call) = dotted_call_error_text(&source);
    assert_eq!((code.as_str(), call.as_str()), ("E1152", "c.bump(extra: nope)"));
}

/// REQ-TYPE-0016
#[test]
fn the_analysis_gives_the_method_spelling_no_type() {
    let source = format!(
        "{VERBS}verb main() -> Int {{ erg c = C {{ n: 1, }}; erg flag: Bool = c.peek(); return 0; }}"
    );
    let (code, call) = dotted_call_error_text(&source);
    assert_eq!((code.as_str(), call.as_str()), ("E1152", "c.peek()"));
}

/// REQ-TYPE-0016
#[test]
fn the_analysis_does_not_count_the_method_spelling_as_a_call_of_a_budget() {
    let source = format!(
        "{VERBS}meta bounded(max_calls: 0u32) verb main() -> Int {{ erg c = C {{ n: 1, }}; return c.bump(); }}"
    );
    let (code, call) = dotted_call_error_text(&source);
    assert_eq!((code.as_str(), call.as_str()), ("E1152", "c.bump()"));
}
