//! The forms in which a program writes a value part by part where it is made.

use super::{Argument, Expr, StructFieldInit, TypeName};

/// A value that is written part by part.
#[derive(Clone, Copy, Debug)]
pub enum WrittenValue<'a> {
    /// A struct literal, or a pack literal, whose parts are the bits of one
    /// scalar.
    Literal(&'a [StructFieldInit]),
    /// An array constructor, whose elements are all zero.
    ZeroedArray,
    /// A variant of an enum with its payload.
    Variant { enum_type: &'a TypeName, variant: &'a str, arguments: &'a [Argument] },
}

impl Expr {
    /// The expression without the parentheses around it.
    pub fn ungrouped(&self) -> &Expr {
        let mut expression = self;
        while let Expr::Grouping { expression: inner, .. } = expression {
            expression = inner;
        }
        expression
    }

    /// How the expression writes its value part by part; `None` for one whose
    /// value a binding, a call or an operation holds.
    pub fn written_value(&self) -> Option<WrittenValue<'_>> {
        match self.ungrouped() {
            Expr::StructLit { fields, .. } => Some(WrittenValue::Literal(fields)),
            Expr::Call { resolved_type: Some(made), .. } if made.is_language_type("Array") => {
                Some(WrittenValue::ZeroedArray)
            }
            Expr::Constructor { enum_type, variant, arguments, .. } => {
                Some(WrittenValue::Variant { enum_type, variant, arguments })
            }
            _ => None,
        }
    }
}

impl Argument {
    /// Whether the argument, at `index` among those of a variant, is written
    /// for the payload field `name`. A payload field without a name is named
    /// by its place.
    pub fn fills_payload(&self, index: usize, name: &str) -> bool {
        match &self.name {
            Some(written) => written == name,
            None => index.to_string() == name,
        }
    }
}
