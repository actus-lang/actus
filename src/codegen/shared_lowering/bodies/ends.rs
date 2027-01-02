//! How an owner ends: its drop contract runs, then its parts end, then its storage is released.

use std::cell::RefCell;

use crate::ast::{BOXED_TYPE_NAME, HeldType, Holding, Role, TypeId};
use crate::codegen::signature::BackendSignature;
use crate::codegen::{
    BackendBlockId, BackendContractError, BackendFunction, BackendInstruction,
    BackendIntegerBinaryOp, BackendIntegerCompareOp, BackendParameter, BackendPassingMode,
    BackendReturn, BackendReturnMode, BackendValueId, BackendValueType, SymbolIdentity, SymbolKind,
};
use crate::lexer::SourceSpan;
use crate::mira::{Part, Projection, TypeEnds};
use crate::runtime as rt;

use super::super::errors::unsupported;
use super::super::lowered_callees::{LoweredCallee, LoweredCallees};
use super::actions::STATUS;
use super::elements::PackedElements;
use super::homes::{Stored, UnitTypes};
use super::memory::Address;
use super::places::{Found, Spot};
use super::writer::FunctionWriter;

/// The ends of the types of a unit. A type whose end takes several steps has a function for them,
/// so a body holds one call for each end and not the steps of every part.
/// REQ-CG-0125
pub(super) struct EndFunctions<'a> {
    pub(super) types: &'a UnitTypes<'a>,
    callees: &'a LoweredCallees,
    namespace: &'a str,
    acting: TypeEnds<'a>,
    /// The types whose function something calls, in the order of the first call.
    called: RefCell<Vec<CalledEnd>>,
}

#[derive(Clone)]
struct CalledEnd {
    ty: TypeId,
    symbol: SymbolIdentity,
    /// The first end that calls the function.
    span: SourceSpan,
}

/// What the end of a value does, apart from the drop contract.
enum Parts {
    /// The fields whose end acts, the one that is declared last first.
    Fields(Vec<Projection>),
    /// For each variant, the payload slots whose end acts, in the same order.
    Variants(Vec<(usize, Vec<Projection>)>),
    Elements(HeldType),
}

impl<'a> EndFunctions<'a> {
    pub(super) fn of(
        types: &'a UnitTypes<'a>,
        callees: &'a LoweredCallees,
        namespace: &'a str,
    ) -> Self {
        let acting = TypeEnds::of(&types.declarations);
        Self { types, callees, namespace, acting, called: RefCell::default() }
    }

    /// The functions that the bodies call, and those that these functions call.
    /// REQ-CG-0125
    pub(super) fn functions(&self) -> Result<Vec<BackendFunction>, BackendContractError> {
        let mut functions = Vec::new();
        loop {
            let next = self.called.borrow().get(functions.len()).cloned();
            let Some(end) = next else { return Ok(functions) };
            functions.push(self.function(end)?);
        }
    }

    /// The function that ends the value of the type at the address that it takes.
    fn function(&self, end: CalledEnd) -> Result<BackendFunction, BackendContractError> {
        let CalledEnd { ty, symbol, span } = end;
        let held = HeldType { ty, holding: Holding::Owned };
        let layout = self.types.layout(held, span)?;
        let mut writer = FunctionWriter::new(self, 1);
        let given = writer.values.allocate(BackendValueType::Pointer);
        let spot = Spot::Memory(Address::of(given, layout));
        writer.end_in_steps(Found { spot, stored: Stored::Bytes(layout), held }, span)?;
        writer.instructions.push(BackendInstruction::Return { value: None, span });
        let parameter = BackendParameter {
            name: "ended".to_owned(),
            role: Role::Dat,
            ty: BackendValueType::Pointer,
            passing: BackendPassingMode::Direct,
        };
        let (role, ty, passing) = (None, BackendValueType::Unit, BackendReturnMode::Direct);
        let signature = BackendSignature {
            symbol,
            parameters: vec![parameter],
            return_value: BackendReturn { role, ty, passing },
        };
        let function = signature.into_function(BackendBlockId(0), writer.blocks());
        function.validate()?;
        Ok(function)
    }

    /// The symbol of the function that ends a value of the type `ty`. A type has one name in a
    /// unit, and the symbol belongs to the unit.
    fn symbol(&self, ty: TypeId, span: SourceSpan) -> Result<SymbolIdentity, BackendContractError> {
        let known = self.called.borrow().iter().find(|end| end.ty == ty).cloned();
        if let Some(CalledEnd { symbol, .. }) = known {
            return Ok(symbol);
        }
        let name = self.types.named(HeldType { ty, holding: Holding::Owned }, span).to_string();
        let symbol = SymbolIdentity::new(self.namespace, SymbolKind::Cleanup, &name)
            .map_err(|error| unsupported(span, error.to_string()))?;
        self.called.borrow_mut().push(CalledEnd { ty, symbol: symbol.clone(), span });
        Ok(symbol)
    }

    fn contract(&self, ty: TypeId) -> Option<&'a LoweredCallee> {
        self.callees.drop_contract(ty)
    }

    /// The parts of a value of the type `ty` whose end acts.
    /// REQ-CLEAN-0027, REQ-CLEAN-0032, REQ-CLEAN-0033, REQ-CLEAN-0100
    fn parts(&self, ty: TypeId) -> Parts {
        let held = HeldType { ty, holding: Holding::Owned };
        if let Some(element) = element_of(held) {
            return match self.acting.act(element) {
                true => Parts::Elements(element),
                false => Parts::Fields(Vec::new()),
            };
        }
        let slots = self.types.declarations.slots(ty).into_iter().rev();
        let mut fields = Vec::new();
        let mut variants: Vec<(usize, Vec<Projection>)> = Vec::new();
        for slot in slots.filter(|slot| self.acting.act(slot.held)) {
            let Part::Payload { variant, .. } = slot.part else {
                fields.push(slot);
                continue;
            };
            match variants.last_mut().filter(|(known, _)| *known == variant) {
                Some((_, slots)) => slots.push(slot),
                None => variants.push((variant, vec![slot])),
            }
        }
        if variants.is_empty() { Parts::Fields(fields) } else { Parts::Variants(variants) }
    }

    /// Whether the end of a value of the type `ty` is at most one step, which needs no function.
    fn is_one_step(&self, ty: TypeId) -> bool {
        let Parts::Fields(fields) = self.parts(ty) else { return false };
        let contract = usize::from(self.contract(ty).is_some());
        let zeroes = usize::from(self.types.declarations.is_zero_on_drop(ty));
        contract + fields.len() + zeroes <= 1
    }

    /// Whether a value of the type of `held` has bytes of a `zero_on_drop` value in its own.
    /// REQ-CLEAN-0108
    pub(super) fn holds_secret(&self, held: HeldType) -> bool {
        if held.holding != Holding::Owned {
            return false;
        }
        self.types.declarations.is_zero_on_drop(held.ty)
            || element_of(held).is_some_and(|element| self.holds_secret(element))
            || self
                .types
                .declarations
                .slots(held.ty)
                .iter()
                .any(|slot| self.holds_secret(slot.held))
    }
}

/// What an array of the type `held` holds; `None` for every other type.
fn element_of(held: HeldType) -> Option<HeldType> {
    let is_array = held.language_name() == Some("Array");
    is_array.then(|| held.ty.arguments().first().copied())?
}

impl FunctionWriter<'_> {
    /// Ends the value at `found`. A value whose end does nothing is left as it is.
    /// REQ-CG-0001, REQ-CG-0007, REQ-CG-0125, REQ-CLEAN-0027, REQ-CLEAN-0057, REQ-CLEAN-0073
    pub(super) fn end(
        &mut self,
        found: Found,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let found = self.reached(found, span)?;
        let held = found.held.owned();
        if !self.ends.acting.act(held) {
            return Ok(());
        }
        match held.language_name() {
            // The bytes of a buffer that is lent end when the new ones take their place.
            Some("Buffer") if matches!(found.spot, Spot::Buffer(_)) => return Ok(()),
            Some("Buffer") => {
                let handle = self.word_at(&found, span)?;
                return self.runtime_action(rt::BUFFER_DROP_SYMBOL, vec![handle], span);
            }
            Some("Region") => {
                let descriptor = self.word_at(&found, span)?;
                let symbol = rt::REGION_DROP_SYMBOL;
                return self.runtime_call(symbol, vec![descriptor], STATUS, span).map(|_| ());
            }
            // Its storage is a place of the frame that made it, and what was placed in it has
            // ended.
            Some("Arena") => return Ok(()),
            Some(name) if name == BOXED_TYPE_NAME => return self.end_of_box(&found, span),
            _ => {}
        }
        if self.lies_apart(&found) {
            return self.end_beside(&found, span);
        }
        let (Spot::Memory(address), Stored::Bytes(_)) = (&found.spot, found.stored) else {
            return self.end_in_steps(found, span);
        };
        if self.ends.is_one_step(held.ty) {
            return self.end_in_steps(found, span);
        }
        let symbol = self.ends.symbol(held.ty, span)?;
        let arguments = vec![self.pointer(*address, span)];
        self.instructions.push(BackendInstruction::Call {
            callee: symbol,
            arguments,
            result: None,
            span,
        });
        Ok(())
    }

    /// Ends the value at `whole` itself: its drop contract takes part while the value is whole,
    /// then its parts end, and a `zero_on_drop` value leaves only zeroes.
    /// REQ-CLEAN-0018, REQ-CLEAN-0027, REQ-CLEAN-0054, REQ-CLEAN-0078, REQ-CLEAN-0080
    fn end_in_steps(&mut self, whole: Found, span: SourceSpan) -> Result<(), BackendContractError> {
        let ty = whole.held.ty;
        if let Some(contract) = self.ends.contract(ty) {
            self.contract_runs(contract, &whole, span)?;
        }
        match self.ends.parts(ty) {
            Parts::Fields(fields) => self.end_of_slots(&whole, fields, span)?,
            Parts::Variants(variants) => self.end_of_variant(&whole, variants, span)?,
            Parts::Elements(element) => self.end_of_elements(&whole, element, span)?,
        }
        if let (true, Spot::Memory(address)) =
            (self.types.declarations.is_zero_on_drop(ty), &whole.spot)
        {
            self.wipe(*address, span)?;
        }
        Ok(())
    }

    /// Lends the value at `whole` to its drop contract.
    fn contract_runs(
        &mut self,
        contract: &LoweredCallee,
        whole: &Found,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let [parameter] = contract.parameters.as_slice() else {
            return Err(unsupported(span, "internal error: a drop contract of several values"));
        };
        let handed = self.lent(whole.clone(), parameter, span)?;
        self.instructions.push(BackendInstruction::Call {
            callee: contract.symbol.clone(),
            arguments: vec![handed.value],
            result: None,
            span,
        });
        self.comes_back(handed, span)
    }

    fn end_of_slots(
        &mut self,
        whole: &Found,
        slots: Vec<Projection>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        slots.into_iter().try_for_each(|slot| {
            let part = self.part(whole.clone(), &slot, span)?;
            self.end(part, span)
        })
    }

    /// Ends the payload of the variant that the enum at `whole` holds.
    /// REQ-CG-0046, REQ-CLEAN-0032
    fn end_of_variant(
        &mut self,
        whole: &Found,
        variants: Vec<(usize, Vec<Projection>)>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let tag = self.tag_at(whole.clone(), span)?;
        let ty = self.values.ty(tag);
        let after = self.new_block();
        for (variant, slots) in variants {
            let asked = self.tag(whole.held.owned(), variant, span)?;
            let asked = self.tag_value(ty, asked, span);
            let holds = self.compared(BackendIntegerCompareOp::Equals, (tag, asked), span);
            let (held, next) = (self.new_block(), self.new_block());
            self.branch(holds, (held, Vec::new()), (next, Vec::new()), span);
            self.begin(held, &[], span);
            self.end_of_slots(whole, slots, span)?;
            self.jump(after, Vec::new(), span);
            self.begin(next, &[], span);
        }
        self.jump(after, Vec::new(), span);
        self.begin(after, &[], span);
        Ok(())
    }

    /// Ends the elements of the array at `whole`, the last one first.
    /// REQ-CLEAN-0033
    fn end_of_elements(
        &mut self,
        whole: &Found,
        element: HeldType,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        const NUMBER: BackendValueType = PackedElements::INDEX;
        let number = |writer: &mut Self, value: u32| writer.tag_value(NUMBER, value, span);
        let capacity = self.types.capacity(whole.held, span)?;
        let count = number(self, capacity);
        let [turn, ending, after] = [(); 3].map(|()| self.new_block());
        self.jump(turn, vec![count], span);
        let left = self.begin(turn, &[NUMBER], span)[0];
        let none = number(self, 0);
        let is_done = self.compared(BackendIntegerCompareOp::Equals, (left, none), span);
        self.branch(is_done, (after, Vec::new()), (ending, Vec::new()), span);
        self.begin(ending, &[], span);
        let one = number(self, 1);
        let last = self.made(NUMBER, |result| BackendInstruction::IntegerBinary {
            result,
            operation: BackendIntegerBinaryOp::Subtract,
            left,
            right: one,
            ty: NUMBER,
            span,
        });
        let part = self.element(whole, (last, span), element, span)?;
        self.end(part, span)?;
        self.jump(turn, vec![last], span);
        self.begin(after, &[], span);
        Ok(())
    }

    pub(super) fn compared(
        &mut self,
        operation: BackendIntegerCompareOp,
        (left, right): (BackendValueId, BackendValueId),
        span: SourceSpan,
    ) -> BackendValueId {
        self.made(BackendValueType::Bool, |result| BackendInstruction::IntegerCompare {
            result,
            operation,
            left,
            right,
            signed: false,
            span,
        })
    }

    /// Ends what the box at `found` holds, and frees its block.
    /// REQ-STD-0018, REQ-STD-0025
    fn end_of_box(&mut self, found: &Found, span: SourceSpan) -> Result<(), BackendContractError> {
        let contents = self.contents_of(found, span)?;
        let contents = self.part(found.clone(), &contents, span)?;
        self.end(contents, span)?;
        self.free(found, span)
    }

    /// Frees the block of the box at `found`. Nothing in it has to end any more.
    /// REQ-CG-0115, REQ-STD-0018
    pub(super) fn free(
        &mut self,
        found: &Found,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let contents = self.contents_of(found, span)?;
        let layout = self.types.layout(contents.held, span)?;
        let block = self.word_at(found, span)?;
        let numbers =
            [layout.size, layout.alignment].map(|number| self.storage_number(number, span));
        let arguments = std::iter::once(Ok(block)).chain(numbers).collect::<Result<_, _>>()?;
        self.runtime_action(rt::BOXED_DROP_SYMBOL, arguments, span)
    }

    pub(super) fn contents_of(
        &self,
        found: &Found,
        span: SourceSpan,
    ) -> Result<Projection, BackendContractError> {
        let held = found.held.ty.arguments().first().copied();
        held.map(|held| Projection { part: Part::Contents, held })
            .ok_or_else(|| unsupported(span, "internal error: a box without contents"))
    }

    /// Ends a value whose bytes do not lie as a value of its type does: a drop contract takes it at
    /// a place that is aligned for it.
    /// REQ-CG-0119
    fn end_beside(&mut self, found: &Found, span: SourceSpan) -> Result<(), BackendContractError> {
        let (Spot::Memory(address), Stored::Bytes(layout)) = (&found.spot, found.stored) else {
            return Err(unsupported(span, "internal error: bytes without a place"));
        };
        let beside = self.beside(layout, self.ends.holds_secret(found.held), span)?;
        self.copy(beside.place, *address, span)?;
        let spot = Spot::Memory(beside.place);
        self.end(Found { spot, stored: found.stored, held: found.held }, span)?;
        self.vacated(found.held, *address, span)?;
        self.leave(beside, span)
    }

    /// The value of the type `held` has left `address` for another place. No secret stays behind.
    /// REQ-CLEAN-0108
    pub(super) fn vacated(
        &mut self,
        held: HeldType,
        address: Address,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        match self.ends.holds_secret(held.owned()) {
            true => self.wipe(address, span),
            false => Ok(()),
        }
    }

    /// Zeroes the bytes at `address` in a way that no back end removes.
    /// REQ-CLEAN-0078
    pub(super) fn wipe(
        &mut self,
        address: Address,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if address.size() == 0 {
            return Ok(());
        }
        let arguments =
            vec![self.pointer(address, span), self.storage_number(address.size(), span)?];
        self.runtime_action(rt::SECURE_ZERO_SYMBOL, arguments, span)
    }
}
