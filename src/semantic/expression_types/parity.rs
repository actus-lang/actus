//! The agreement of the types that the analysis works out again with the records (ADR-0148,
//! step M1).
//!
//! Until every rule reads the records, three functions work out the type of an expression from its
//! parts: [`Analyzer::resolved_type_name`], [`Analyzer::expression_type_name`] and
//! [`Analyzer::expression_type`]. A build with debug assertions compares each of their answers with
//! the record of the node, so a rule that reads the record instead judges as it did before.

use crate::ast::{
    BuiltinType, Expr, HeldType, TypeName, is_type_constructor_callee, lookup_builtin_type,
};
use crate::semantic::analyzer::{Analyzer, canonical_type_name, is_integer_type_name};

impl Analyzer {
    /// Compares `answer`, the type that was worked out for `expression`, with its record.
    /// REQ-CG-0050
    pub(in crate::semantic) fn assert_type_parity(&self, expression: &Expr, answer: &TypeName) {
        let Some(held) = self.compared_record(expression) else { return };
        let worked_out = self.compared_type(answer);
        let agrees = worked_out.is_none_or(|worked_out| worked_out == held)
            || self.takes_the_type_of_its_place(expression, held);
        assert!(agrees, "{}", fault(expression, held, &canonical_type_name(answer)));
    }

    /// Compares the text `answer`, which names the type that was worked out for `expression`.
    /// REQ-CG-0050, REQ-CG-0078
    pub(in crate::semantic) fn assert_text_parity(&self, expression: &Expr, answer: &str) {
        let Some(held) = self.compared_record(expression) else { return };
        let recorded = canonical_type_name(&self.spelled(held, expression.span()));
        let agrees = recorded == numbers_as_counted(answer)
            || self.takes_the_type_of_its_place(expression, held);
        assert!(agrees, "{}", fault(expression, held, answer));
    }

    /// Compares the builtin type `answer` that was worked out for `expression`. It is `Int` for
    /// a number of every integer type. Beside a verb with the name of a type of the language, that
    /// function takes the constructor of the type for a call of the verb, so the value of a
    /// constructor is not compared here.
    /// REQ-CG-0050
    pub(in crate::semantic) fn assert_builtin_parity(
        &self,
        expression: &Expr,
        answer: BuiltinType,
    ) {
        let Some(held) = self.compared_record(expression) else { return };
        let recorded = self.spelled(held, expression.span());
        let agrees = lookup_builtin_type(&recorded.name) == Some(answer)
            || (answer == BuiltinType::Int && is_integer_type_name(&recorded.name))
            || is_type_constructor_callee(&canonical_type_name(&recorded));
        assert!(agrees, "{}", fault(expression, held, answer.spec().name));
    }

    /// The type in the record of `expression`; `None` where there is nothing to compare: a node
    /// without a record, a literal that is still open, a node that control leaves and whose form
    /// names no type, and a conditional whose value nobody receives.
    fn compared_record(&self, expression: &Expr) -> Option<HeldType> {
        let recorded = self.recorded(expression.id());
        recorded.filter(|_| !expression.is_plain_numeric_literal())?.named_type()
    }
}

/// `text` with each capacity in it as the number that it counts, `016` as `16` and `00` as `0`: two
/// spellings of one type (REQ-TYPE-0081).
fn numbers_as_counted(text: &str) -> String {
    let parts = text.split_inclusive(|character: char| !character.is_alphanumeric());
    let counted = parts.map(|part| {
        let digits = part.bytes().take_while(u8::is_ascii_digit).count();
        let leading = part.bytes().take(digits.saturating_sub(1));
        &part[leading.take_while(|digit| *digit == b'0').count()..]
    });
    counted.collect()
}

fn fault(expression: &Expr, held: HeldType, answer: &str) -> String {
    let node = format!("{expression:?}").chars().take(240).collect::<String>();
    format!("the record {held:?} differs from the type `{answer}` that is worked out of {node}")
}
