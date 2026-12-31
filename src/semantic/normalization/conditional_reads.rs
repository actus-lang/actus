//! A read of a conditional value (ADR-0133, REQ-CG-0036).
//!
//! `(case k { 1 => p, _ => q(), }).count` reads a field of the value of the
//! arm that is taken. The action takes part with that value, so the read
//! belongs to the arm: before analysis the expression is written
//! `case k { 1 => p.count, _ => q().count, }`. Every arm then follows the
//! rules of a read of what the arm names or makes: an owner is only observed
//! by the read of a scalar, a field that is taken leaves its owner, and a
//! value that the arm makes is a temporary of the arm. The same holds for an
//! element, and for a path of both. Only the path is written once for each
//! arm, and a path neither acts nor declares a name: an element whose index
//! acts is read from the value that is chosen, once that is bound
//! (`evaluation_steps`).
//!
//! `ref case k { 1 => p, _ => q, }` observes the value of the arm that is
//! taken as well, so an arm that names an owner of the verb only lends it to
//! the observer: the arm is written `ref p` (REQ-VIEW-0109).

use std::collections::BTreeSet;

use crate::ast::{
    Block, CaseBody, Expr, IfBranch, NodeId, NodeIds, Program, Rewriting, Stmt, TopLevelDecl,
    VerbDecl,
};
use crate::lexer::SourceSpan;

use super::declared_parts::DeclaredParts;
use super::evaluation_steps::PartUse;
use super::generated_locals::is_pure_scalar;
use crate::semantic::calls::shapes::expression_span;

/// REQ-CG-0036: gives every read of a conditional value in the verbs of
/// `program` to the arms of the conditional.
/// REQ-OWN-0139: but an element that a call observes stays a read of the value that is chosen.
pub(super) fn distribute_reads(program: &mut Program, declared: &DeclaredParts) {
    let distribute_in = |verb: &mut VerbDecl| {
        let mut observed = ObservedElements { declared, elements: BTreeSet::new() };
        verb.rewrite_body(&mut observed);
        verb.rewrite_body(&mut ConditionalReads { chosen_first: observed.elements });
    };
    for declaration in &mut program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => distribute_in(verb),
            TopLevelDecl::Perform(perform) => perform.methods.iter_mut().for_each(distribute_in),
            _ => {}
        }
    }
}

/// Finds the elements of conditional values that the calls of a verb observe.
struct ObservedElements<'a> {
    declared: &'a DeclaredParts,
    elements: BTreeSet<NodeId>,
}

impl Rewriting for ObservedElements<'_> {
    fn expression(&mut self, expression: &mut Expr, _ids: &mut NodeIds) {
        let Expr::Call { callee, arguments, .. } = expression else { return };
        let observed = self.declared.observed_arguments(callee, arguments);
        self.elements.extend(observed.into_iter().filter_map(chosen_element));
    }
}

/// The element of a conditional value on the path `place`, when the arms agree on who holds the
/// value: each of them makes it, or each of them names one that has an owner. The value of other
/// arms ends on one path and not on the other, so no step can hold it.
/// REQ-OWN-0139
fn chosen_element(place: &Expr) -> Option<NodeId> {
    match place {
        Expr::FieldAccess { object, .. } => chosen_element(object),
        Expr::Index { target, id, .. } => {
            let mut value = target.as_ref();
            while let Expr::FieldAccess { object, .. } = value {
                value = object;
            }
            match is_conditional_value(value) {
                true => arms_agree(value).then_some(*id),
                false => chosen_element(target),
            }
        }
        _ => None,
    }
}

fn arms_agree(conditional: &Expr) -> bool {
    let mut arms = conditional.clone();
    observe_chosen(&mut arms, &mut NodeIds::default());
    let (mut lent, mut made) = (false, false);
    count_arms(&mut arms, &mut |observes| match observes {
        true => lent = true,
        false => made = true,
    });
    lent != made
}

fn count_arms(conditional: &mut Expr, found: &mut dyn FnMut(bool)) {
    each_value(conditional, &mut |arm| match is_conditional_value(arm) {
        true => count_arms(arm, found),
        false => found(matches!(arm, Expr::Borrow { .. })),
    });
}

struct ConditionalReads {
    /// The elements that are read from the value that is chosen, once a step holds it.
    chosen_first: BTreeSet<NodeId>,
}

impl Rewriting for ConditionalReads {
    fn expression(&mut self, expression: &mut Expr, ids: &mut NodeIds) {
        if !matches!(expression, Expr::Index { id, .. } if self.chosen_first.contains(id)) {
            distribute(expression, ids);
        }
        if let Expr::Borrow { expression, .. } = expression {
            observe_chosen(expression, ids);
        }
    }
}

/// Lets each arm of `value`, when it is a conditional value, lend the owner it
/// names.
/// REQ-VIEW-0109
pub(super) fn observe_chosen(value: &mut Expr, ids: &mut NodeIds) {
    if is_conditional_value(value) {
        observe_arms(value, &mut Vec::new(), ids);
    }
}

/// Whether `value` is a conditional value, one of whose arms observes what it names.
pub(super) fn observes_an_arm(value: &mut Expr) -> bool {
    let mut observes = false;
    if is_conditional_value(value) {
        each_value(value, &mut |arm| {
            observes |= matches!(arm, Expr::Borrow { .. }) || observes_an_arm(arm);
        });
    }
    observes
}

/// Gives `expression`, when it reads a conditional value, to the arms of it.
///
/// REQ-CG-0048: the conditional and the value of each arm keep their
/// identities. The read is written once for each arm, so each arm holds a copy
/// of it, whose nodes take new identities.
///
/// REQ-TYPE-0059: the conditional keeps the number of steps that it gave away, so the analysis
/// finds what every arm chooses and compares the types of that.
fn distribute(expression: &mut Expr, ids: &mut NodeIds) {
    let whole = expression_span(expression);
    let Some(read) = read_value_mut(expression) else { return };
    let mut conditional = read.take();
    let reading = expression.clone();
    each_value(&mut conditional, &mut |value| {
        let span = SourceSpan::new(expression_span(value).start, whole.end);
        let mut read = with_span(reading.clone(), span);
        read.renumber(ids);
        if let Some(slot) = read_slot(&mut read) {
            *slot = value.take();
        }
        distribute(&mut read, ids);
        *value = read;
    });
    if let Expr::If { reads, .. } | Expr::Case { reads, .. } = &mut conditional {
        *reads += 1;
    }
    *expression = with_span(conditional, whole);
}

/// The conditional value that `expression` reads, when each arm of it can hold
/// the rest of the expression.
fn read_value_mut(expression: &mut Expr) -> Option<&mut Expr> {
    read_slot(expression).filter(|read| is_conditional_value(read))
}

/// The value that `expression` reads by a path that does not act: the object
/// of a field, and the base of an element whose index only computes a value.
fn read_slot(expression: &mut Expr) -> Option<&mut Expr> {
    match expression {
        Expr::FieldAccess { object, .. } => Some(object),
        Expr::Index { target, index, .. } if is_pure_scalar(index) => Some(target),
        _ => None,
    }
}

/// Whether `expression` reads an element of a conditional value that was not given to its arms,
/// because its index acts or a call observes the element.
/// REQ-CG-0036, REQ-OWN-0139
pub(super) fn reads_chosen_element(expression: &Expr) -> bool {
    matches!(expression, Expr::Index { target, .. } if is_conditional_value(target))
}

/// Whether evaluating `expression` reads such an element, so that a step binds the value that is
/// chosen first.
/// REQ-CG-0036
pub(super) fn chooses_before_index(expression: &Expr) -> bool {
    reads_chosen_element(expression)
        || expression.evaluated_parts().into_iter().any(chooses_before_index)
}

/// Lets a field or a payload of `expression` that observes a participant observe the one that a
/// conditional value chooses.
/// REQ-VIEW-0109
pub(super) struct ObservedParts<'a> {
    pub(in crate::semantic) declared: &'a DeclaredParts,
}

impl Rewriting for ObservedParts<'_> {
    fn expression(&mut self, expression: &mut Expr, ids: &mut NodeIds) {
        match expression {
            Expr::StructLit { name, type_arguments, fields, span, .. } => {
                let uses = self.declared.field_uses((name, *span), type_arguments, fields);
                for (field, part_use) in fields.iter_mut().zip(uses) {
                    if matches!(part_use, PartUse::Participant) {
                        observe_chosen(&mut field.value, ids);
                    }
                }
            }
            Expr::Constructor { enum_type, variant, arguments, .. } => {
                let uses = self.declared.payload_uses(enum_type.as_ref(), variant, arguments);
                for (argument, part_use) in arguments.iter_mut().zip(uses) {
                    if matches!(part_use, PartUse::Participant) {
                        observe_chosen(&mut argument.expression, ids);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Whether `expression` is a conditional value: a `case`, or an `if` with an
/// `else`, that yields a value.
pub(in crate::semantic) fn is_conditional_value(expression: &Expr) -> bool {
    match expression {
        Expr::Case { .. } => true,
        Expr::If { else_branch, .. } => match else_branch {
            Some(IfBranch::Block(_)) => true,
            Some(IfBranch::ElseIf(nested)) => is_conditional_value(nested),
            None => false,
        },
        _ => false,
    }
}

/// Applies `rewrite` to the value that each arm of `conditional` yields. An
/// arm that yields none, because it leaves the verb or the loop, is left as
/// it is.
fn each_value(conditional: &mut Expr, rewrite: &mut dyn FnMut(&mut Expr)) {
    match conditional {
        Expr::If { then_branch, else_branch, .. } => {
            block_value(then_branch, rewrite);
            branch_value(else_branch.as_mut(), rewrite);
        }
        Expr::Case { branches, .. } => {
            for branch in branches {
                match &mut branch.body {
                    CaseBody::Expression(value) => rewrite(value),
                    CaseBody::Block(block) => block_value(block, rewrite),
                }
            }
        }
        _ => {}
    }
}

fn branch_value(branch: Option<&mut IfBranch>, rewrite: &mut dyn FnMut(&mut Expr)) {
    match branch {
        Some(IfBranch::Block(block)) => block_value(block, rewrite),
        Some(IfBranch::ElseIf(nested)) => each_value(nested, rewrite),
        None => {}
    }
}

/// Applies `rewrite` to the value of `block`: its last expression, written with a `;` or without,
/// or the value of the `if` statement that ends it. A `;` stays where it is, so an arm that it
/// leaves without a value, as it does in an `if`, has none after the rewrite either.
/// REQ-CG-0036
fn block_value(block: &mut Block, rewrite: &mut dyn FnMut(&mut Expr)) {
    match block.statements.last_mut() {
        Some(Stmt::Expression { expression, span, .. }) => {
            let terminator = span.end - expression_span(expression).end;
            rewrite(expression);
            *span = SourceSpan::new(span.start, expression_span(expression).end + terminator);
        }
        Some(Stmt::If { then_branch, else_branch, .. }) => {
            block_value(then_branch, rewrite);
            branch_value(else_branch.as_mut(), rewrite);
        }
        _ => {}
    }
}

/// `expression`, a read or a conditional, at the span `at`.
fn with_span(mut expression: Expr, at: SourceSpan) -> Expr {
    if let Expr::FieldAccess { span, .. }
    | Expr::Index { span, .. }
    | Expr::Call { span, .. }
    | Expr::If { span, .. }
    | Expr::Case { span, .. } = &mut expression
    {
        *span = at;
    }
    expression
}

/// A name that an arm declares, or that its pattern binds.
struct Inner {
    name: String,
    /// The pattern of a `case` that observes its subject binds the name: it is no owner, and a
    /// part of it stays with the owner of the subject.
    observes: bool,
}

/// Writes `ref` before the value of every arm of `conditional` that names an
/// owner declared outside the arm, a part of what the pattern of a `case` that
/// observes binds, or a part of a value that nothing holds. An owner that the
/// arm itself declares, or that the pattern of a `case dat` binds, leaves the
/// arm as its value.
/// GitHub issue #303.
/// REQ-VIEW-0109
fn observe_arms(conditional: &mut Expr, inner: &mut Vec<Inner>, ids: &mut NodeIds) {
    match conditional {
        Expr::If { then_branch, else_branch, .. } => {
            observe_block(then_branch, inner, ids);
            observe_branch(else_branch.as_mut(), inner, ids);
        }
        Expr::Case { mode, branches, .. } => {
            let observes = *mode != crate::ast::CaseMode::Dat;
            for branch in branches {
                let declared = inner.len();
                let bound = branch.pattern.binding_names();
                inner.extend(bound.map(|name| Inner { name: name.to_owned(), observes }));
                match &mut branch.body {
                    CaseBody::Expression(value) => observe_value(value, inner, ids),
                    CaseBody::Block(block) => observe_block(block, inner, ids),
                }
                inner.truncate(declared);
            }
        }
        _ => {}
    }
}

fn observe_branch(branch: Option<&mut IfBranch>, inner: &mut Vec<Inner>, ids: &mut NodeIds) {
    match branch {
        Some(IfBranch::Block(block)) => observe_block(block, inner, ids),
        Some(IfBranch::ElseIf(nested)) => observe_arms(nested, inner, ids),
        None => {}
    }
}

/// The value of the block is its last expression, written with a `;` or without, or the value of
/// the `if` statement that ends it: whoever observes the conditional receives it either way.
/// REQ-VIEW-0118
fn observe_block(block: &mut Block, inner: &mut Vec<Inner>, ids: &mut NodeIds) {
    let declared = inner.len();
    inner.extend(block.statements.iter().filter_map(|statement| match statement {
        Stmt::OwnerDecl { name, .. } => Some(Inner { name: name.clone(), observes: false }),
        _ => None,
    }));
    match block.statements.last_mut() {
        Some(Stmt::Expression { expression, .. }) => observe_value(expression, inner, ids),
        Some(Stmt::If { then_branch, else_branch, .. }) => {
            observe_block(then_branch, inner, ids);
            observe_branch(else_branch.as_mut(), inner, ids);
        }
        _ => {}
    }
    inner.truncate(declared);
}

fn observe_value(value: &mut Expr, inner: &mut Vec<Inner>, ids: &mut NodeIds) {
    if is_conditional_value(value) {
        return observe_arms(value, inner, ids);
    }
    let is_part = matches!(value.ungrouped(), Expr::FieldAccess { .. } | Expr::Index { .. });
    let bound = value.place_root().map(|root| inner.iter().rev().find(|one| one.name == root));
    let observed = match bound {
        Some(Some(inner)) => inner.observes && is_part,
        Some(None) => true,
        None => is_part,
    };
    if !observed {
        return;
    }
    let span = expression_span(value);
    let place = value.take();
    *value = Expr::Borrow { expression: Box::new(place), span, id: ids.fresh() };
}
