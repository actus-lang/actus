use crate::ast::{Block, DeclarationIdentity, Expr, ForBinding, Role, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::{
    Analyzer, cast_literal_fits, expression_span, is_integer_type_name,
};
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::program_facts::LARGEST_VALUE;

impl Analyzer {
    /// REQ-OWN-0065: the range binding must be `erg`. REQ-CLEAN-0071: `break`, `continue` and `return`
    /// use the cleanup plan of the loop.
    /// REQ-CG-0052: the binding of the loop is recorded as the owner of its number.
    pub(in crate::semantic::analyzer) fn visit_for_range(
        &mut self,
        binding: &ForBinding,
        start: &Expr,
        end: &Expr,
        body: &Block,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if binding.role != Role::Erg {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidArgumentRole {
                    callee: "for".to_owned(),
                    parameter: "range binding must use `erg`".to_owned(),
                },
                span: binding.span,
            });
        }
        let type_name = self.visit_range_start(binding, start)?;
        self.visit_range_bound(end, "range end", &type_name)?;
        self.enter_scope(body.span);
        self.loop_boundaries.push(self.scopes.len() - 1);
        self.enter_loop_ownership(body);
        let binding_type = self.resolve_binding_type(Some(&type_name), start, span)?;
        self.bind(Role::Erg, binding.name.clone(), binding_type, binding.span)?;
        let index = self.binding(&binding.name, binding.span)?;
        self.binding_type_names.insert(index, type_name.clone());
        // The binding of the loop is a participant that counts with this type.
        self.record_participant(binding.id, &Role::Erg, Some(&type_name), false);
        let result = self.visit_block(body);
        let result = self.leave_loop_ownership(body, true, result);
        self.loop_boundaries.pop();
        self.leave_scope();
        result
    }

    /// REQ-TYPE-0070: a bound of a range is a number of the type `counted` that the loop counts
    /// with, or a literal without a suffix, which takes that type. A bound whose every arm leaves
    /// has no value, and the loop never runs.
    fn visit_range_bound(
        &mut self,
        bound: &Expr,
        name: &str,
        counted: &TypeName,
    ) -> Result<(), SemanticError> {
        self.visit_expression_with_expected(bound, Some(counted))?;
        if literal_takes_type(&counted.name, bound)
            || self.value_has_type(counted, bound)
            || bound.arms_always_leave()
        {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: "for".to_owned(),
                parameter: name.to_owned(),
                expected: counted.name.clone(),
                found: self.expression_type_name(bound).unwrap_or_else(|| "unknown".to_owned()),
            },
            span: expression_span(bound),
        })
    }

    /// Visits the start of a range, once, because it can hand an owner over, and gives the integer
    /// type that the range binding counts with: the type that the binding declares, which is
    /// expected of the start, or without one the type of the start, which is `Int` for a literal
    /// without a suffix.
    /// REQ-TYPE-0053: the type is taken with the identity of what its name names, and it is an
    /// integer type of the language. A type that the program declares and a type parameter are
    /// rejected, also when they have the name of an integer type; the message then names the
    /// found type by its identity, which tells it from the type of the language. A start that
    /// has no value, because every arm of it leaves, counts with `Int`: the loop never runs.
    /// REQ-TYPE-0063: the start is received by the loop, so the type that the place around the
    /// loop expects does not reach it.
    fn visit_range_start(
        &mut self,
        binding: &ForBinding,
        start: &Expr,
    ) -> Result<TypeName, SemanticError> {
        // A literal without a suffix is visited with the type that it takes, and every other start
        // of a binding that declares no type is visited first, for the type that it has.
        let takes_type = binding.written_type.is_some() || start.is_plain_numeric_literal();
        if !takes_type {
            self.visit_consumed_expression(start)?;
        }
        let counted = binding.written_type.clone();
        let counted = counted.or_else(|| self.resolved_type_name(start));
        let counted = counted.or_else(|| self.builtin_type_name(start, binding.span));
        let int = || TypeName::builtin("Int", Vec::new(), None, binding.span);
        let counted = counted_type(binding, counted.unwrap_or_else(int))?;
        if takes_type {
            self.visit_range_bound(start, "range start", &counted)?;
        }
        Ok(counted)
    }

    /// A loop over an array counts its elements from zero. REQ-CG-0048: the zero that the loop
    /// counts from is not written in the verb, so it takes an identity that follows those of
    /// the verb. REQ-CLEAN-0101: the loop reads the elements' count alone, so an array that nothing
    /// holds ends before the first turn.
    pub(in crate::semantic::analyzer) fn visit_for_array(
        &mut self,
        binding: &ForBinding,
        collection: &Expr,
        body: &Block,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.visit_expression(collection)?;
        let held = self.type_of(collection);
        let looped = held.map(|held| self.contents_type(self.spelled(held, collection.span())));
        let looped = looped.filter(|type_name| type_name.is_language_type("Array"));
        let Some(array) = looped else {
            return Err(SemanticError {
                kind: SemanticErrorKind::TypeMismatch {
                    callee: "for".to_owned(),
                    parameter: "array source".to_owned(),
                    expected: "fixed Array".to_owned(),
                    found: "non-array".to_owned(),
                },
                span,
            });
        };
        self.reject_narrow_index(binding, &array)?;
        self.release_read_operand(collection, expression_span(collection));
        let zero = Expr::Integer {
            value: "0".to_owned(),
            suffix: binding.ty.clone(),
            span: binding.span,
            id: self.operand_node_ids.fresh(),
        };
        self.visit_for_range(binding, &zero, &zero, body, span)
    }

    /// Rejects the binding of a loop over `array` whose type cannot hold the last index. A const
    /// parameter as the capacity stands for that of the largest array (REQ-TYPE-0038).
    /// REQ-TYPE-0074
    fn reject_narrow_index(
        &self,
        binding: &ForBinding,
        array: &TypeName,
    ) -> Result<(), SemanticError> {
        let written = binding.written_type.as_ref();
        let Some(counted) = written.filter(|written| is_language_integer(written)) else {
            return Ok(());
        };
        let capacity = array.arguments.get(1).and_then(|capacity| capacity.name.parse().ok());
        let last = capacity.unwrap_or(LARGEST_VALUE).saturating_sub(1).to_string();
        if self.accepted || cast_literal_fits(&last, false, &counted.name) {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: "for".to_owned(),
                parameter: "range binding".to_owned(),
                expected: format!("an integer type that holds the index {last}"),
                found: counted.name.clone(),
            },
            span: binding.span,
        })
    }
}

/// `counted` as the type that `binding` counts with, when it is an integer type of the language.
/// REQ-TYPE-0053
fn counted_type(binding: &ForBinding, counted: TypeName) -> Result<TypeName, SemanticError> {
    if is_language_integer(&counted) {
        return Ok(TypeName { span: binding.span, ..counted });
    }
    Err(SemanticError {
        kind: SemanticErrorKind::TypeMismatch {
            callee: "for".to_owned(),
            parameter: "range binding".to_owned(),
            expected: "integer".to_owned(),
            found: found_type_text(&counted),
        },
        span: binding.span,
    })
}

/// REQ-TYPE-0053: whether `type_name` is an integer type of the language by the identity of
/// what its name names: `Int`, `Usize`, or `u1` to `u128` and `i1` to `i128`.
fn is_language_integer(type_name: &TypeName) -> bool {
    let Some(DeclarationIdentity::Builtin { name }) = type_name.resolved_identity() else {
        return false;
    };
    is_integer_type_name(name)
}

/// REQ-TYPE-0053: how the message names the type `found` that is not an integer of the
/// language. A declared type or a type parameter with the name of an integer type is named by
/// its identity, so that it is not read as the type of the language; any other type is named
/// as the program spells it.
fn found_type_text(found: &TypeName) -> String {
    let named_like_an_integer = found
        .resolved_identity()
        .and_then(DeclarationIdentity::declared_name)
        .is_some_and(is_integer_type_name);
    match found.resolved {
        Some(identity) if named_like_an_integer => identity.canonical_key().to_owned(),
        _ => found.name.clone(),
    }
}
