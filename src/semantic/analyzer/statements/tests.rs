//! Unit tests of the type that a binding keeps.

use crate::ast::{DeclarationIdentity, Expr, NodeIds, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;

/// REQ-CG-0049
///
/// A call of `buffer_length` gives a number and nothing but its builtin form says so. The
/// binding that takes it keeps the `Int` of the language, with its identity, at the span of
/// the declaration.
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
    let mut analyzer = Analyzer::default();
    assert_eq!(analyzer.resolved_type_name(&call), None);

    analyzer.record_binding_type(&Role::Erg, 0, None, &call, declaration);

    let kept = analyzer.binding_type_names.get(&0).expect("the binding has a type");
    assert_eq!(kept, &TypeName::builtin("Int", Vec::new(), None, declaration));
    let int = DeclarationIdentity::Builtin { name: "Int".to_owned() };
    assert_eq!(kept.resolved_identity(), Some(&int));
    assert_eq!(kept.span, declaration);
}
