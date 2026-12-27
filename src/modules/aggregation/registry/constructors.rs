//! The resolution that turns a dotted call or a field access whose target
//! names an enum type into a constructor (ADR-0136).

use crate::ast::{DeclarationIdentity, Expr, TypeName};

use super::declarations::{DeclarationRegistry, Named};

impl DeclarationRegistry {
    /// REQ-TYPE-0015: a dotted call or a field access whose target names an
    /// enum type becomes `Expr::Constructor`, with the type, the variant and
    /// the arguments; a variant without a payload has no arguments. A target
    /// that is a value keeps its spelling: a field access stays one, and a
    /// dotted call stays the method spelling that is rejected with `E1152`
    /// before the analysis. The type was resolved by the annotation of the node, so the
    /// constructor carries the type that annotation computed. REQ-CG-0048: the constructor is the
    /// same node in another form, so it keeps the identity of the expression it was.
    pub(super) fn resolve_constructor(&self, expression: &mut Expr) {
        let constructor = match expression {
            Expr::FieldAccess { field, resolved_type, span, id, .. }
                if resolved_type.as_ref().is_some_and(|named| self.names_an_enum(named)) =>
            {
                Expr::Constructor {
                    enum_type: resolved_type.take(),
                    variant: std::mem::take(field),
                    arguments: Vec::new(),
                    parentheses: false,
                    span: *span,
                    id: *id,
                }
            }
            _ => return,
        };
        *expression = constructor;
    }

    /// REQ-TYPE-0015: the dotted call form of the resolution. `enum_type` is
    /// the type its target spells once resolved, when it resolved at all. REQ-CG-0048: the
    /// constructor keeps the identity of the dotted call it was.
    pub(super) fn resolve_dotted_constructor(
        &self,
        expression: &mut Expr,
        enum_type: Option<TypeName>,
    ) {
        let Expr::DottedCall { name, arguments, span, id, .. } = expression else {
            return;
        };
        let Some(enum_type) = enum_type.filter(|named| self.names_an_enum(named)) else { return };
        *expression = Expr::Constructor {
            enum_type: Some(enum_type),
            variant: std::mem::take(name),
            arguments: std::mem::take(arguments),
            parentheses: true,
            span: *span,
            id: *id,
        };
    }

    /// REQ-TYPE-0094: `Ok(..)` and `Err(..)` without a type and without a path are the constructors
    /// of a `Result` whose type is the one of their place. A verb cannot have these names; a role
    /// method can, and the call of one writes the participant that acts, `Ok(self: abs task)`.
    /// REQ-CG-0048: the constructor keeps the identity of the call it was.
    pub(super) fn resolve_contextual_constructor(expression: &mut Expr) {
        let Expr::Call { callee, resolved_type: None, generic_arguments, arguments, span, id } =
            expression
        else {
            return;
        };
        let acts = arguments.first().is_some_and(|first| first.name.as_deref() == Some("self"));
        if !matches!(callee.as_str(), "Ok" | "Err") || !generic_arguments.is_empty() || acts {
            return;
        }
        *expression = Expr::Constructor {
            enum_type: None,
            variant: std::mem::take(callee),
            arguments: std::mem::take(arguments),
            parentheses: true,
            span: *span,
            id: *id,
        };
    }

    /// Whether `named`, the type that the part before the last dot names, is an enum: one that a
    /// module declares, or one that the language declares (`Option`). The declaration answers and
    /// not its name, since a struct or a pack may have the name of an enum of the language or of
    /// another module.
    /// REQ-TYPE-0093
    fn names_an_enum(&self, named: &TypeName) -> bool {
        match named.resolved_identity() {
            Some(DeclarationIdentity::Builtin { name }) => crate::ast::is_builtin_enum_name(name),
            Some(identity) => self
                .declarations
                .get(&(Named::Type, identity.key()))
                .is_some_and(|registered| registered.kind == "enum"),
            None => false,
        }
    }
}
