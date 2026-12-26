//! Unit tests of the type that a binding keeps.

use crate::ast::{DeclarationIdentity, Expr, HeldType, NodeIds, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::analyzer::Analyzer;

/// REQ-CG-0049
///
/// The record of a call of `buffer_length` says that it gives a number. The binding that takes it
/// keeps the `Int` of the language, with its identity, at the span of the declaration.
#[test]
fn a_binding_of_the_number_of_an_intrinsic_keeps_the_builtin_type() {
    let declaration = SourceSpan::new(4, 40);
    let call = Expr::Call {
        callee: "buffer_length".to_owned(),
        resolved_type: None,
        generic_arguments: Vec::new(),
        arguments: Vec::new(),
        span: SourceSpan::new(12, 39),
        id: NodeIds::default().fresh(),
    };
    let number = TypeName::builtin("Int", Vec::new(), None, call.span());
    let mut analyzer = Analyzer::default();

    analyzer
        .record_nodes(|analyzer| {
            analyzer.record(call.id(), NodeYield::Value(HeldType::of(&number).expect("a type")));
            analyzer.record_binding_type(&Role::Erg, 0, None, &call, declaration);
            Ok(())
        })
        .expect("nothing is judged");

    let kept = analyzer.binding_type_names.get(&0).expect("the binding has a type");
    assert_eq!(kept, &TypeName::builtin("Int", Vec::new(), None, declaration));
    let int = DeclarationIdentity::Builtin { name: "Int".to_owned() };
    assert_eq!(kept.resolved_identity(), Some(&int));
    assert_eq!(kept.span, declaration);
}
