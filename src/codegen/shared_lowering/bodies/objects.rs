//! Dynamic objects: a participant together with the methods by which its type performs a role.

use std::collections::BTreeMap;

use crate::ast::{
    DispatchMode, HeldType, Param, PerformDecl, Program, Role, RoleDecl, RoleId, TopLevelDecl,
    TypeId,
};
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendLayoutProvider, BackendValueId,
    BackendValueType, SymbolIdentity, canonical_slot_order, lower_parameter, vtable_symbol,
};
use crate::lexer::SourceSpan;
use crate::mira::{Body, Local, Operand, Part, contents};
use crate::semantic::{CallableId, MethodId};

use super::super::errors::unsupported;
use super::super::lowered_callees::{LoweredCallee, LoweredCallees, LoweredParameter};
use super::arguments::Handed;
use super::blocks::BodyLowering;

/// The roles that the participants of a program perform as dynamic objects.
/// REQ-CG-0012
pub(super) struct DynamicObjects {
    tables: BTreeMap<(RoleId, TypeId), RoleTable>,
    /// Where each method lies in the table of every type that performs its role.
    methods: BTreeMap<MethodId, TableSlot>,
}

/// The methods by which a type performs the methods that a role declares.
struct RoleTable {
    symbol: SymbolIdentity,
    slots: Vec<SymbolIdentity>,
    /// How the methods take the participant that they observe.
    receiver: LoweredParameter,
}

/// The slot of a method, and a performance of it, whose participants and whose result a call of
/// every other one has too.
struct TableSlot {
    performance: CallableId,
    slot: u32,
}

/// A dynamic object that a call acts on: its record, and the slot of the method.
pub(super) struct DynamicReceiver {
    record: BackendValueId,
    slot: u32,
}

impl DynamicObjects {
    /// The roles that the types of `program` perform, those of its context included. A scalar is no
    /// participant, so it is no dynamic object.
    /// REQ-CG-0012, REQ-TYPE-0049
    pub(super) fn of(
        program: &Program,
        (callees, layouts): (&LoweredCallees, &dyn BackendLayoutProvider),
        namespace: &str,
    ) -> Result<Self, BackendContractError> {
        let mut objects = Self { tables: BTreeMap::new(), methods: BTreeMap::new() };
        let roles = program.declarations.iter().filter_map(|declaration| match declaration {
            TopLevelDecl::Role(role) => Some((RoleId::declared(role.identity?)?, role)),
            _ => None,
        });
        let roles = roles.collect::<BTreeMap<_, _>>();
        for declaration in &program.declarations {
            let TopLevelDecl::Perform(perform) = declaration else { continue };
            let role = perform.role.and_then(|id| Some((id, *roles.get(&id)?)));
            let target = HeldType::of(&perform.target).ok().map(|held| held.ty);
            let (Some(role), Some(target)) = (role, target) else { continue };
            if perform.target.names_value() || objects.tables.contains_key(&(role.0, target)) {
                continue;
            }
            objects.add(perform, (role, target), (callees, layouts), namespace)?;
        }
        Ok(objects)
    }

    fn add(
        &mut self,
        perform: &PerformDecl,
        ((id, role), target): ((RoleId, &RoleDecl), TypeId),
        (callees, layouts): (&LoweredCallees, &dyn BackendLayoutProvider),
        namespace: &str,
    ) -> Result<(), BackendContractError> {
        let missing = || unsupported(perform.span, "internal error: a method without a symbol");
        let methods = role.methods.iter().map(|method| {
            let method = MethodId { role: id, name: method.name.clone() };
            let performance = CallableId::Performed { method: method.clone(), target };
            let symbol = callees.of(&performance).ok_or_else(missing)?.symbol.clone();
            Ok((method, performance, symbol))
        });
        let mut methods = methods.collect::<Result<Vec<_>, BackendContractError>>()?;
        canonical_slot_order(&mut methods, |(_, _, symbol)| symbol.as_str());
        let slots = methods.iter().map(|(_, _, symbol)| symbol.clone()).collect();
        for (slot, (method, performance, _)) in (0..).zip(methods) {
            self.methods.entry(method).or_insert(TableSlot { performance, slot });
        }
        let namespace = perform.module_import_namespace.as_deref().unwrap_or(namespace);
        let name = perform.target.stable_symbol_name();
        let symbol = vtable_symbol(namespace, &perform.role_symbol_name(), &name)
            .map_err(|error| unsupported(perform.span, error.to_string()))?;
        let receiver = Param {
            role: Role::Abs,
            name: "self".to_owned(),
            dispatch: DispatchMode::Static,
            ty: perform.target.clone(),
            span: perform.span,
        };
        let receiver = lower_parameter(&receiver, layouts)?;
        let receiver = LoweredParameter {
            ty: receiver.ty,
            mode: receiver.passing,
            takes_value: false,
            dynamic_role: None,
        };
        self.tables.insert((id, target), RoleTable { symbol, slots, receiver });
        Ok(())
    }

    /// Whether a type of the program performs `role` as a participant.
    fn are_made(&self, role: RoleId) -> bool {
        self.tables.keys().any(|(performed, _)| *performed == role)
    }

    /// A dynamic participant that `body` takes and no program makes, so that the body never acts.
    /// REQ-CG-0012
    pub(super) fn never_made<'b>(&self, body: &'b Body) -> Option<&'b Local> {
        let mut objects = body.locals.iter().filter(|local| local.kind.is_dynamic());
        objects.find(|object| role_of(object.ty).is_none_or(|role| !self.are_made(role)))
    }
}

/// The role that the type of a dynamic participant names.
fn role_of(ty: TypeId) -> Option<RoleId> {
    RoleId::declared(ty.declaration())
}

impl<'a> BodyLowering<'a> {
    /// The dynamic object of `role` that `operand` is for a callee: the object itself when the
    /// participant is one already, and otherwise a record of the participant, as the methods of its
    /// type take it, and of the table of these methods. A box that does not perform the role lends
    /// what it holds.
    /// REQ-CG-0012, REQ-CG-0013
    pub(super) fn object(
        &mut self,
        operand: &Operand,
        role: TypeId,
        span: SourceSpan,
    ) -> Result<Handed, BackendContractError> {
        let named = operand.place().and_then(|place| Some((place.clone(), place.slot(self.body)?)));
        let (mut place, mut held) =
            named.ok_or_else(|| unsupported(span, "internal error: an object without a place"))?;
        let whole = self.body.local(place.local).filter(|_| place.path.is_empty());
        if whole.is_some_and(|local| local.kind.is_dynamic()) {
            return self.operand(operand, span).map(Handed::only);
        }
        let objects = self.objects;
        let role = role_of(role);
        let table = loop {
            let table = role.and_then(|role| objects.tables.get(&(role, held.ty)));
            match (table, contents(held)) {
                (Some(table), _) => break table,
                (None, Some(inside)) => {
                    place = place.then(Part::Contents, inside);
                    held = inside;
                }
                (None, None) => {
                    return Err(unsupported(span, "internal error: a type without its methods"));
                }
            }
        };
        let handed = self.handed(&Operand::Observed(place), &table.receiver, span)?;
        let (vtable, slots) = (table.symbol.clone(), table.slots.clone());
        Ok(handed.into_object(|data| {
            self.writer.made(BackendValueType::Pointer, |result| {
                BackendInstruction::DynamicObjectConstruct { result, data, vtable, slots, span }
            })
        }))
    }

    /// The performance of `method` whose participants a call of it has, and the object that
    /// `receiver` is.
    /// REQ-CG-0012
    pub(super) fn dynamic_method(
        &mut self,
        method: &MethodId,
        receiver: &Operand,
        span: SourceSpan,
    ) -> Result<(&'a LoweredCallee, DynamicReceiver), BackendContractError> {
        let found = self.objects.methods.get(method);
        let found =
            found.and_then(|found| Some((self.callees.of(&found.performance)?, found.slot)));
        let (callee, slot) =
            found.ok_or_else(|| unsupported(span, "internal error: a method without a slot"))?;
        let record = self.operand(receiver, span)?;
        Ok((callee, DynamicReceiver { record, slot }))
    }
}

impl DynamicReceiver {
    /// The call of the method with `arguments`, the participants behind the receiver.
    pub(super) fn call(
        self,
        callee: SymbolIdentity,
        arguments: Vec<BackendValueId>,
        result: Option<BackendValueId>,
        span: SourceSpan,
    ) -> BackendInstruction {
        let Self { record: receiver, slot } = self;
        BackendInstruction::DynamicCall { callee, receiver, slot, arguments, result, span }
    }
}
