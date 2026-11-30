//! The resolution that turns a dotted call or a field access whose target
//! names an enum type into a constructor (ADR-0136).

use crate::ast::Expr;

use super::declarations::DeclarationRegistry;
use super::resolution::is_builtin_enum_name;

impl DeclarationRegistry {
    /// REQ-TYPE-0015: a dotted call or a field access whose target names an
    /// enum type becomes `Expr::Constructor`, with the type, the variant and
    /// the arguments; a variant without a payload has no arguments. A target
    /// that is a value keeps its spelling: a field access stays one, and a
    /// dotted call stays the method spelling that the analysis rejects with
    /// `E1152`. The type was resolved by the annotation of the node, so the
    /// constructor carries the type that annotation computed.
    pub(super) fn resolve_constructor(&self, expression: &mut Expr) {
        let constructor = match expression {
            Expr::MethodCall { receiver, method, arguments, resolved_type, span }
                if resolved_type.is_some() && self.names_an_enum(receiver) =>
            {
                Expr::Constructor {
                    enum_type: resolved_type.take().expect("checked above"),
                    variant: std::mem::take(method),
                    arguments: std::mem::take(arguments),
                    span: *span,
                }
            }
            Expr::FieldAccess { object, field, resolved_type, span }
                if resolved_type.is_some() && self.names_an_enum(object) =>
            {
                Expr::Constructor {
                    enum_type: resolved_type.take().expect("checked above"),
                    variant: std::mem::take(field),
                    arguments: Vec::new(),
                    span: *span,
                }
            }
            _ => return,
        };
        *expression = constructor;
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
        self.enum_names.contains(member) || is_builtin_enum_name(member)
    }
}
