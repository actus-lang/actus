use std::collections::BTreeMap;

use crate::ast::{Expr, GenericParam, GenericParamKind, NodeId, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::errors::{SemanticError, SemanticErrorKind};

/// What an instance puts in place of a const generic parameter: the number or the parameter that
/// stands for it, and the type that the declaration gives the parameter.
#[derive(Clone, Debug, Eq, PartialEq)]
struct ConstArgument {
    given: TypeName,
    domain: String,
}

impl ConstArgument {
    /// `written` as an argument of the type `domain`. A parameter of the verb around it stays that
    /// parameter; an argument that names no declaration is the number that it spells.
    /// REQ-TYPE-0082
    fn new(written: &TypeName, domain: &TypeName) -> Self {
        let mut given = written.clone();
        given.resolved = given
            .resolved
            .or_else(|| TypeName::constant(&written.name, &written.name, written.span).resolved);
        Self { given, domain: domain.name.clone() }
    }
}

/// A deterministic mapping from declaration parameters to concrete type arguments.
///
/// This is the semantic input for future monomorphization. It does not emit code
/// or allocate a backend representation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TypeSubstitution {
    bindings: BTreeMap<String, TypeName>,
    const_bindings: BTreeMap<String, ConstArgument>,
    call_bindings: BTreeMap<(String, usize, usize), String>,
    written_slots: BTreeMap<NodeId, Vec<String>>,
}

impl TypeSubstitution {
    pub(crate) fn for_type(
        type_name: &str,
        parameters: &[GenericParam],
        arguments: &[TypeName],
        span: SourceSpan,
    ) -> Result<Self, SemanticError> {
        if parameters.len() != arguments.len() {
            return Err(SemanticError {
                kind: SemanticErrorKind::GenericArityMismatch {
                    name: type_name.to_owned(),
                    expected: parameters.len(),
                    found: arguments.len(),
                },
                span,
            });
        }
        let mut bindings = BTreeMap::new();
        let mut const_bindings = BTreeMap::new();
        for (parameter, argument) in parameters.iter().zip(arguments) {
            match &parameter.kind {
                GenericParamKind::Type => {
                    bindings.insert(parameter.name.clone(), argument.clone());
                }
                GenericParamKind::Const { domain } => {
                    const_bindings
                        .insert(parameter.name.clone(), ConstArgument::new(argument, domain));
                }
            }
        }
        let (call_bindings, written_slots) = Default::default();
        Ok(Self { bindings, const_bindings, call_bindings, written_slots })
    }

    /// The same substitution with the instance that each generic call of the body reaches, by the
    /// name it calls and where it is.
    pub(crate) fn with_call_bindings(
        self,
        call_bindings: BTreeMap<(String, usize, usize), String>,
    ) -> Self {
        Self { call_bindings, ..self }
    }

    /// REQ-CG-0057: the same substitution with the payload slots that the arguments of each
    /// constructor and the sub-patterns of each pattern of the verb stand for as the verb is
    /// written ([`crate::semantic::WrittenVerb`]), by the identity of the node.
    pub(crate) fn with_written_slots(self, written_slots: BTreeMap<NodeId, Vec<String>>) -> Self {
        Self { written_slots, ..self }
    }

    /// REQ-CG-0057: the name of the payload slot that each argument of the constructor, or each
    /// sub-pattern of the pattern, `node` stands for in the verb as it is written, in the order
    /// they are written; `None` for a node that writes none.
    pub(crate) fn written_slots(&self, node: NodeId) -> Option<&[String]> {
        self.written_slots.get(&node).map(Vec::as_slice)
    }

    pub(crate) fn apply_call(&self, name: &str, span: SourceSpan) -> Option<&str> {
        self.call_bindings.get(&(name.to_owned(), span.start, span.end)).map(String::as_str)
    }

    pub(crate) fn apply_const(&self, name: &str) -> Option<&str> {
        self.const_bindings.get(name).map(|argument| argument.given.name.as_str())
    }

    /// The expression that the read of the const generic parameter `name` is in the instance: the
    /// number as a literal of the type that the parameter declares.
    /// REQ-CG-0059: the instance reads a value of the type that its verb read (`N: Usize` gives a
    /// `Usize`), so the types of the written verb hold for every instance of it.
    pub(crate) fn const_value(&self, name: &str, span: SourceSpan, id: NodeId) -> Option<Expr> {
        let ConstArgument { given, domain } = self.const_bindings.get(name)?;
        Some(Expr::Integer { value: given.name.clone(), suffix: Some(domain.clone()), span, id })
    }

    // Used by the forthcoming monomorphization pass after concrete instances
    // become reachable from the semantic type graph.
    #[allow(dead_code)]
    pub(crate) fn apply(&self, type_name: &TypeName) -> TypeName {
        if let Some(argument) = self.bindings.get(&type_name.name) {
            return Self::replace_root(argument, type_name);
        }
        if let Some(argument) = self.const_bindings.get(&type_name.name) {
            return Self::replace_root(&argument.given, type_name);
        }
        TypeName {
            name: type_name.name.clone(),
            arguments: type_name.arguments.iter().map(|argument| self.apply(argument)).collect(),
            reference_role: type_name.reference_role.clone(),
            span: type_name.span,
            resolved: type_name.resolved,
        }
    }

    fn replace_root(argument: &TypeName, source: &TypeName) -> TypeName {
        let mut substituted = argument.clone();
        substituted.span = source.span;
        if source.reference_role.is_some() {
            substituted.reference_role = source.reference_role.clone();
        }
        substituted
    }
}

#[cfg(test)]
mod tests {
    use super::TypeSubstitution;
    use crate::ast::{GenericParam, TypeName};
    use crate::lexer::SourceSpan;

    fn ty(name: &str) -> TypeName {
        TypeName {
            name: name.to_owned(),
            arguments: Vec::new(),
            reference_role: None,
            span: SourceSpan::new(0, 1),
            resolved: None,
        }
    }

    #[test]
    fn substitutes_nested_type_applications() {
        let parameters = vec![GenericParam {
            name: "T".to_owned(),
            kind: crate::ast::GenericParamKind::Type,
            bound: None,
            bounds: Vec::new(),
            span: ty("T").span,
        }];
        let substitution =
            TypeSubstitution::for_type("Box", &parameters, &[ty("Int")], ty("Box").span)
                .expect("arity should match");
        let applied = TypeName {
            name: "Result".to_owned(),
            arguments: vec![
                ty("T"),
                TypeName {
                    name: "Array".to_owned(),
                    arguments: vec![ty("T")],
                    reference_role: None,
                    span: ty("Array").span,
                    resolved: None,
                },
            ],
            reference_role: None,
            span: ty("Result").span,
            resolved: None,
        };
        assert_eq!(substitution.apply(&applied).arguments[0].name, "Int");
        assert_eq!(substitution.apply(&applied).arguments[1].arguments[0].name, "Int");
    }

    #[test]
    fn preserves_reference_role_when_substituting_a_generic_root() {
        let parameters = vec![GenericParam {
            name: "T".to_owned(),
            kind: crate::ast::GenericParamKind::Type,
            bound: None,
            bounds: Vec::new(),
            span: ty("T").span,
        }];
        let substitution =
            TypeSubstitution::for_type("Box", &parameters, &[ty("Int")], ty("Box").span)
                .expect("arity should match");
        let source = TypeName {
            name: "T".to_owned(),
            arguments: Vec::new(),
            reference_role: Some(crate::ast::Role::Abs),
            span: SourceSpan::new(4, 5),
            resolved: None,
        };
        let substituted = substitution.apply(&source);
        assert_eq!(substituted.name, "Int");
        assert_eq!(substituted.reference_role, Some(crate::ast::Role::Abs));
        assert_eq!(substituted.span, source.span);
    }

    #[test]
    fn exposes_const_arguments_for_expression_specialization() {
        let parameters = vec![GenericParam {
            name: "N".to_owned(),
            kind: crate::ast::GenericParamKind::Const { domain: ty("Usize") },
            bound: None,
            bounds: Vec::new(),
            span: ty("N").span,
        }];
        let substitution =
            TypeSubstitution::for_type("Buffer", &parameters, &[ty("4")], ty("Buffer").span)
                .expect("arity should match");
        assert_eq!(substitution.apply_const("N"), Some("4"));
        let applied = substitution.apply(&ty("N"));
        assert_eq!(
            applied.resolved_identity(),
            Some(&crate::ast::DeclarationIdentity::constant("4")),
        );

        let array_parameters = vec![GenericParam {
            name: "N".to_owned(),
            kind: crate::ast::GenericParamKind::Const { domain: ty("Usize") },
            bound: None,
            bounds: Vec::new(),
            span: ty("N").span,
        }];
        let array_substitution =
            TypeSubstitution::for_type("Array", &array_parameters, &[ty("64")], ty("Array").span)
                .expect("array arity should match");
        let template = TypeName::builtin(
            "Array",
            vec![TypeName::builtin("u8", Vec::new(), None, ty("u8").span), ty("N")],
            None,
            ty("Array").span,
        );
        let expected = TypeName::builtin(
            "Array",
            vec![
                TypeName::builtin("u8", Vec::new(), None, ty("u8").span),
                TypeName::constant("64", "64", ty("64").span),
            ],
            None,
            ty("Array").span,
        );
        assert_eq!(array_substitution.apply(&template), expected);
    }
}
