//! The resolution that turns a dotted call or a field access whose target
//! names an enum type into a constructor (ADR-0136).

use crate::ast::{Expr, TypeName};

use super::declarations::DeclarationRegistry;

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
            Expr::FieldAccess { object, field, resolved_type, span, id }
                if resolved_type.is_some() && self.names_an_enum(object) =>
            {
                Expr::Constructor {
                    enum_type: resolved_type.take().expect("checked above"),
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
        let Expr::DottedCall { target, name, arguments, span, id, .. } = expression else {
            return;
        };
        let Some(enum_type) = enum_type else { return };
        if !self.names_an_enum(target) {
            return;
        }
        *expression = Expr::Constructor {
            enum_type,
            variant: std::mem::take(name),
            arguments: std::mem::take(arguments),
            parentheses: true,
            span: *span,
            id: *id,
        };
    }

    /// Whether `target`, the part of a dotted call or a field access before
    /// the last dot, spells an enum type: an enum of the program, one that a
    /// module declares and a namespace qualifies (`ns::Mode`), or one the
    /// compiler declares itself, with or without type arguments
    /// (`Result[Int, IoError]`). Enums are known by their simple name, as the
    /// analysis knows them, because every declaration of a unit has a
    /// unit-unique name (ADR-0110).
    fn names_an_enum(&self, target: &Expr) -> bool {
        let name = match target {
            Expr::Identifier { name, .. } => name,
            Expr::Index { target, .. } => {
                let Expr::Identifier { name, .. } = target.as_ref() else { return false };
                name
            }
            _ => return false,
        };
        let spelling = name.split('[').next().unwrap_or(name);
        let member = spelling.rsplit("::").next().unwrap_or(spelling);
        self.enum_names.contains(member) || crate::ast::is_builtin_enum_name(member)
    }
}
