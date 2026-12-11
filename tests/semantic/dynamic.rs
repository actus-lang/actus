use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    DynamicRoleType, FatPointerLayout, ScalarViewTypeError, SemanticErrorKind, analyze,
};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program)
}

const WRITER_SOURCE: &str = "
    struct File { value: Int, }
    role Writer { verb write(abs self: Self) -> Int; }
    perform Writer for File {
        verb write(abs self: File) -> Int { return self.value; }
    }
";

#[test]
fn accepts_dynamic_abs_parameter_for_a_performed_type() {
    let source = format!(
        "{WRITER_SOURCE}
         verb send(abs writer: dynamic Writer) -> Int {{ return 0; }}
         verb main() {{ erg file = File {{ value: 1, }}; send(writer: ref file); }}"
    );
    let model = analyze_source(&source).expect("performed type should satisfy dynamic role");

    assert_eq!(
        model.dynamic_roles,
        vec![DynamicRoleType {
            role_name: "Writer".to_owned(),
            layout: FatPointerLayout::DYNAMIC_ROLE,
        }]
    );
}

#[test]
fn dynamic_role_calls_propagate_the_role_effect_contract() {
    let source = "struct File { value: Int, } role Writer { meta effect(\"filesystem\") verb write(abs self: Self) -> Int; } perform Writer for File { meta effect(\"filesystem\") verb write(abs self: File) -> Int { return self.value; } } verb send(abs writer: dynamic Writer) -> Int { return write(self: abs writer); }";
    let error = analyze_source(source).expect_err("dynamic callers must declare role effects");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::UndeclaredEffect { ref callee, effect }
            if callee == "write" && effect == actus::ast::Effect::Filesystem
    ));

    let declared = source.replace(
        "verb send(abs writer: dynamic Writer)",
        "meta effect(\"filesystem\") verb send(abs writer: dynamic Writer)",
    );
    analyze_source(&declared).expect("declared dynamic effect should pass");
}

#[test]
fn rejects_dynamic_parameter_without_abs_role() {
    let error = analyze_source("verb send(erg writer: dynamic Writer) { }")
        .expect_err("dynamic roles must be borrowed");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::DynamicRequiresAbs { parameter } if parameter == "writer"
    ));
}

#[test]
fn rejects_unknown_dynamic_role() {
    let error = analyze_source("verb send(abs writer: dynamic Missing) { }")
        .expect_err("unknown dynamic roles must fail");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::UnknownDynamicRole { name } if name == "Missing"
    ));
}

#[test]
fn rejects_dynamic_argument_without_matching_performance() {
    let source = format!(
        "{WRITER_SOURCE}
         struct Other {{ value: Int, }}
         verb send(abs writer: dynamic Writer) -> Int {{ return 0; }}
         verb main() {{ erg other = Other {{ value: 1, }}; send(writer: ref other); }}"
    );
    let error = analyze_source(&source).expect_err("a dynamic role requires a performance");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::DynamicRoleMismatch { role, found }
            if role == "Writer" && found == "Other"
    ));
}

/// REQ-TYPE-0013
#[test]
fn accepts_passing_a_dynamic_object_on_to_a_parameter_of_the_same_role() {
    let source = format!(
        "{WRITER_SOURCE}
         verb inner(abs writer: dynamic Writer) -> Int {{ return 0; }}
         verb outer(abs writer: dynamic Writer) -> Int {{ return inner(writer: abs writer); }}"
    );
    analyze_source(&source).expect("a dynamic object of the role is a dynamic object of the role");
}

/// REQ-TYPE-0013
#[test]
fn rejects_passing_a_dynamic_object_to_a_parameter_of_another_role() {
    let source = format!(
        "{WRITER_SOURCE}
         role Reader {{ verb read(abs self: Self) -> Int; }}
         perform Reader for File {{
             verb read(abs self: File) -> Int {{ return self.value; }}
         }}
         verb inner(abs reader: dynamic Reader) -> Int {{ return 0; }}
         verb outer(abs writer: dynamic Writer) -> Int {{ return inner(reader: abs writer); }}"
    );
    let error = analyze_source(&source).expect_err("a Writer object is not a Reader object");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::DynamicRoleMismatch { role, .. } if role == "Reader"
    ));
}

/// REQ-TYPE-0049
#[test]
fn a_scalar_is_no_dynamic_object() {
    let verbs = "role Count { verb count(abs self: Self) -> Int; } struct Row { n: Int, } \
        perform Count for Int { verb count(abs self: Int) -> Int { return self; } } \
        perform Count for Row { verb count(abs self: Row) -> Int { return self.n; } } \
        verb total(abs of: dynamic Count) -> Int { return count(self: abs of); } \
        verb more(abs of: dynamic Count) -> Int { return total(of: abs of); }";
    let analyzed = |body: &str| analyze_source(&format!("{verbs} verb main() {{ {body} }}"));
    for body in ["erg s = total(of: abs 4);", "erg n = 4; erg s = more(of: abs n);"] {
        let error = analyzed(body).expect_err(body);
        assert!(
            matches!(
                &error.kind,
                SemanticErrorKind::ScalarViewType(ScalarViewTypeError::DynamicObject { type_name })
                    if type_name == "Int"
            ),
            "{body}: {error:?}"
        );
    }
    let row = "erg r = Row { n: 1, }; erg s = more(of: abs r); erg n = count(self: abs 4);";
    analyzed(row).expect(row);
}

#[test]
fn models_dynamic_roles_as_data_and_vtable_pointer_words() {
    let layout = FatPointerLayout::DYNAMIC_ROLE;
    assert_eq!(layout.data_ptr_word, 0);
    assert_eq!(layout.vtable_ptr_word, 1);
    assert_eq!(layout.word_count, 2);
    assert_eq!(layout.alignment_words, 1);
}
