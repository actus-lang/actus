//! Which payload slot of a variant each argument of a constructor and each sub-pattern of a
//! pattern stands for (ADR-0154). The analysis of constructors and of patterns and the
//! normalization ask here, so the pairing has one definition; the lowering reads what the analysis
//! recorded.

use crate::ast::{Argument, EnumPayload, NodeId, PatternBinding, TypeName, VariantPayload};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::resolutions::Resolution;

/// The name of each payload slot that `payload` declares, in the order of the declaration, with
/// the type it is declared with: the name of a field, or the place of a positional slot.
pub(crate) fn declared_slots(payload: &EnumPayload) -> Vec<(String, &TypeName)> {
    match payload {
        EnumPayload::Unit => Vec::new(),
        EnumPayload::Tuple(types) => {
            types.iter().enumerate().map(|(place, slot)| (place.to_string(), slot)).collect()
        }
        EnumPayload::Struct(fields) => {
            fields.iter().map(|field| (field.name.clone(), &field.ty)).collect()
        }
    }
}

/// The name that each of `arguments` of a constructor writes for its slot, if it writes one.
pub(crate) fn argument_names(arguments: &[Argument]) -> Vec<Option<&str>> {
    arguments.iter().map(|argument| argument.name.as_deref()).collect()
}

/// A sub-pattern as a pattern writes it: the name it writes for its slot, if it writes one,
/// the binding that receives what the slot holds, and where the sub-pattern stands.
pub(crate) struct SubPattern<'a> {
    pub(crate) name: Option<&'a str>,
    pub(crate) binding: &'a PatternBinding,
    pub(crate) span: SourceSpan,
}

/// The sub-patterns that `payload` writes, in the order they are written.
pub(crate) fn sub_patterns(payload: &VariantPayload) -> Vec<SubPattern<'_>> {
    match payload {
        VariantPayload::Unit => Vec::new(),
        VariantPayload::Positional(bindings) => bindings
            .iter()
            .map(|binding| SubPattern { name: None, binding, span: binding.span })
            .collect(),
        VariantPayload::Named(patterns) => patterns
            .iter()
            .map(|item| SubPattern {
                name: Some(item.name.as_str()),
                binding: &item.binding,
                span: item.span,
            })
            .collect(),
    }
}

/// For each of `written` arguments of a constructor, or sub-patterns of a pattern, the place
/// among `slots` of the payload slot that it stands for. `slots` are the payload slots of the
/// variant in the order of its declaration, each with its name and whether it holds something;
/// `written` gives the name that each one writes for its slot, if it writes one. `None` for one
/// that stands for no slot.
///
/// REQ-TYPE-0057, REQ-TYPE-0058: one that names its slot stands for the slot of that name.
/// The ones without a name stand for the slots that hold something, in the order of those
/// slots: a slot of the type `Void` holds nothing, and nothing is written for it.
/// REQ-CG-0056, REQ-CG-0057: the lowering reads the pairs that the analysis recorded, and an
/// instance of a generic verb those of its verb as it is written.
pub(crate) fn slots_stood_for<'a>(
    written: impl IntoIterator<Item = Option<&'a str>>,
    slots: &[(&str, bool)],
) -> Vec<Option<usize>> {
    let mut holding = (0..slots.len()).filter(|place| slots[*place].1);
    let stood_for = |name: Option<&str>| match name {
        Some(name) => slots.iter().position(|(slot, _)| *slot == name),
        None => holding.next(),
    };
    written.into_iter().map(stood_for).collect()
}

/// [`slots_stood_for`] as the analysis reads a program that is written, or the number of
/// slots that hold something when `written` is another number.
///
/// REQ-TYPE-0057, REQ-TYPE-0058: a program writes one argument, or one sub-pattern, for each
/// slot that holds something (`E1041` otherwise).
/// REQ-DIAG-0031, REQ-DIAG-0032: a program that writes one for every slot of the variant has
/// written one for each slot of the type `Void` too. They stand for the slots one by one, so
/// that the one written for a `Void` slot is rejected where it stands (`E1141`). So is one that
/// names a `Void` slot, whatever the number of the others is.
pub(crate) fn slots_written_by_a_program(
    written: &[Option<&str>],
    slots: &[(&str, bool)],
) -> Result<Vec<Option<usize>>, usize> {
    let held = slots.iter().filter(|(_, holds)| *holds).count();
    let names_void = slots.iter().any(|(slot, holds)| !holds && written.contains(&Some(*slot)));
    if written.len() == held || names_void {
        return Ok(slots_stood_for(written.iter().copied(), slots));
    }
    if written.len() != slots.len() {
        return Err(held);
    }
    let one_by_one = |(place, name): (usize, &Option<&str>)| match name {
        Some(name) => slots.iter().position(|(slot, _)| slot == name),
        None => Some(place),
    };
    Ok(written.iter().enumerate().map(one_by_one).collect())
}

impl Analyzer {
    /// [`slots_stood_for`] as the analysis reads what the constructor or the pattern `node` writes.
    /// A program that is written is held to the count ([`slots_written_by_a_program`]). A body
    /// that was judged before keeps the pairs that its first judgement found: the instance of a
    /// generic verb may give `Void` to a type parameter, and its verb was held to the count as it
    /// is written.
    /// REQ-CG-0057, REQ-CG-0096
    pub(in crate::semantic) fn judged_slots(
        &self,
        node: NodeId,
        written: &[Option<&str>],
        slots: &[(&str, bool)],
    ) -> Result<Vec<Option<usize>>, usize> {
        match self.named_before(node) {
            Some(Resolution::Variant(before)) => {
                Ok(before.slots.iter().copied().map(Some).collect())
            }
            _ => slots_written_by_a_program(written, slots),
        }
    }

    /// The place among `slots` of the payload slot that each of the sub-patterns `written` of the
    /// pattern `pattern` stands for, as [`Analyzer::judged_slots`] reads them: `slots` are the payload slots of
    /// the variant, each with its name and its type in the enum that is matched. A pattern of
    /// another number of sub-patterns, which the analysis rejects, is read by its names alone.
    pub(in crate::semantic) fn matched_slots(
        &self,
        pattern: NodeId,
        written: &[SubPattern<'_>],
        slots: &[(String, TypeName)],
    ) -> Vec<Option<usize>> {
        let holds = slots.iter().map(|(name, slot)| (name.as_str(), !slot.holds_nothing()));
        let holds = holds.collect::<Vec<_>>();
        let names = written.iter().map(|item| item.name).collect::<Vec<_>>();
        let by_names = |_| slots_stood_for(names.iter().copied(), &holds);
        self.judged_slots(pattern, &names, &holds).unwrap_or_else(by_names)
    }
}
