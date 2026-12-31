//! The dynamic dispatch tables of the shared lowering (ADR-0017,
//! REQ-CG-0012): which concrete types perform each role, the vtable of each
//! pair, and the slot of each role method. They are built once per program from the
//! declarations, so every call and every object built from a concrete value
//! agrees on the symbol and the slot order of a vtable.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DispatchMode, Param, PerformDecl, Program, Role, TopLevelDecl, VerbDecl};
use crate::semantic::{CallableId, MethodId};

use super::{BackendLayoutProvider, BackendPassingMode, BackendSignature, SymbolIdentity};

/// A performance of a role method with the namespace its symbol lives in.
struct Performer<'a> {
    perform: &'a PerformDecl,
    method: &'a VerbDecl,
    signature: &'a BackendSignature,
    namespace: &'a str,
}

/// The vtable of a role for one concrete type.
pub(crate) struct VtableSpec {
    pub(crate) symbol: SymbolIdentity,
    /// The performances of the role methods in the canonical slot order.
    pub(crate) slots: Vec<SymbolIdentity>,
    /// Whether every method that a dynamic object takes part in, one that
    /// observes its receiver, takes it by address, which a data pointer can
    /// stand for. A receiver that is a scalar is passed by value.
    pub(crate) receiver_by_address: bool,
}

/// Whether the receiver is one address: that of a value held in memory, or the value of a handle
/// such as a buffer or a box.
fn takes_one_address(receiver: &crate::codegen::BackendParameter) -> bool {
    match receiver.passing {
        BackendPassingMode::Borrowed { .. } | BackendPassingMode::ExclusiveScalarLoan { .. } => {
            true
        }
        BackendPassingMode::Direct => receiver.ty == crate::codegen::BackendValueType::Pointer,
        _ => false,
    }
}

/// The function whose signature types the indirect call of a role method.
pub(crate) struct CarrierSpec {
    /// The performance, whose parameters and whose result the call has.
    pub(crate) callee: CallableId,
    pub(crate) symbol: SymbolIdentity,
    pub(crate) slot: u32,
}

#[derive(Default)]
pub(crate) struct DynamicDispatch {
    vtables: BTreeMap<(String, String), VtableSpec>,
    /// By the method that a call names.
    carriers: BTreeMap<MethodId, CarrierSpec>,
}

impl DynamicDispatch {
    /// REQ-CG-0012: the vtables and carriers of `performances`, those of the unit `namespace` and
    /// of its context; the methods of each role come from its declaration in `program`, or are the
    /// methods every performer has.
    pub(super) fn new(
        namespace: &str,
        program: &Program,
        performances: &[(&PerformDecl, &VerbDecl, BackendSignature)],
        layouts: &impl BackendLayoutProvider,
    ) -> Self {
        let performers = performances.iter().map(|(perform, method, signature)| Performer {
            perform,
            method,
            signature,
            namespace: perform.module_import_namespace.as_deref().unwrap_or(namespace),
        });
        let performers = performers.collect::<Vec<_>>();
        let role_methods = role_method_names(&performers, program);
        let mut groups: BTreeMap<(String, String), Vec<&Performer<'_>>> = BTreeMap::new();
        for performer in &performers {
            let key = (
                plain_role(&performer.perform.role_name).to_owned(),
                layouts.type_key(&performer.perform.target),
            );
            groups.entry(key).or_default().push(performer);
        }
        let mut dispatch = Self::default();
        for ((role, target), group) in groups {
            let Some(methods) = role_methods.get(&role) else { continue };
            dispatch.add_vtable(&role, target, &group, methods);
        }
        dispatch
    }

    fn add_vtable(
        &mut self,
        role: &str,
        target: String,
        group: &[&Performer<'_>],
        methods: &BTreeSet<String>,
    ) {
        let mut slots = methods
            .iter()
            .filter_map(|method| {
                group.iter().find(|performer| performer.method.name == *method).copied()
            })
            .collect::<Vec<_>>();
        if slots.len() != methods.len() {
            return;
        }
        crate::codegen::canonical_slot_order(&mut slots, |performer| {
            performer.signature.symbol.as_str()
        });
        let Some(first) = slots.first() else { return };
        let target_name = first.perform.target.stable_symbol_name();
        let role_name = first.perform.role_symbol_name();
        let Ok(symbol) = crate::codegen::vtable_symbol(first.namespace, &role_name, &target_name)
        else {
            return;
        };
        let observing = slots.iter().filter(|performer| {
            performer.method.params.first().is_some_and(|receiver| receiver.role == Role::Abs)
        });
        let receiver_by_address = observing
            .map(|performer| performer.signature.parameters.first())
            .all(|receiver| receiver.is_some_and(takes_one_address));
        if receiver_by_address {
            for (slot, performer) in slots.iter().enumerate() {
                let name = &performer.method.name;
                let callee = CallableId::of_method(performer.perform, name);
                let (Some(callee), Some(role)) = (callee, performer.perform.role) else { continue };
                let symbol = performer.signature.symbol.clone();
                let carrier = CarrierSpec { callee, symbol, slot: slot as u32 };
                let method = MethodId { role, name: name.clone() };
                self.carriers.entry(method).or_insert(carrier);
            }
        }
        let slots = slots.iter().map(|performer| performer.signature.symbol.clone()).collect();
        self.vtables
            .insert((role.to_owned(), target), VtableSpec { symbol, slots, receiver_by_address });
    }

    /// Why one of `parameters` takes no participant: it is a dynamic object of a role that no type
    /// of the program performs, or scalars alone.
    /// REQ-CG-0012
    pub(crate) fn unperformed_role(&self, parameters: &[Param]) -> Option<String> {
        let dynamic = parameters.iter().filter(|one| one.dispatch == DispatchMode::Dynamic);
        let unperformed = dynamic.map(|parameter| plain_role(&parameter.ty.name));
        unperformed
            .filter(|role| !self.has_objects(role))
            .map(|role| format!("no program makes a dynamic object of the role `{role}`"))
            .next()
    }

    fn has_objects(&self, role: &str) -> bool {
        self.vtables
            .iter()
            .any(|((performed, _), vtable)| performed == role && vtable.receiver_by_address)
    }

    /// The vtable of `role` for the type of the key `target` (`BackendLayoutProvider::type_key`).
    pub(crate) fn vtable(&self, role: &str, target: &str) -> Option<&VtableSpec> {
        self.vtables.get(&(plain_role(role).to_owned(), target.to_owned()))
    }

    pub(crate) fn carrier(&self, method: &MethodId) -> Option<&CarrierSpec> {
        self.carriers.get(method)
    }
}

/// REQ-MOD-0013, REQ-CG-0012: the name a role is dispatched by. Plan annotation spells every role
/// by its identity (`Speaker`, or `wire_home::Speaker` when two modules declare one), so the
/// spelling is the key: dropping a qualifier would make two roles of one name one role.
pub(crate) fn plain_role(name: &str) -> &str {
    name
}

fn role_method_names(
    performers: &[Performer<'_>],
    program: &Program,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut declared: BTreeMap<String, BTreeSet<String>> = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Role(role) => Some((
                role.name.clone(),
                role.methods.iter().map(|method| method.name.clone()).collect(),
            )),
            _ => None,
        })
        .collect();
    let mut shared: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut seen: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for performer in performers {
        let key = (
            plain_role(&performer.perform.role_name).to_owned(),
            performer.perform.target.canonical_lookup_key(),
        );
        seen.entry(key).or_default().insert(performer.method.name.clone());
    }
    for ((role, _), names) in seen {
        shared
            .entry(role)
            .and_modify(|known| *known = known.intersection(&names).cloned().collect())
            .or_insert(names);
    }
    for (role, names) in shared {
        declared.entry(role).or_insert(names);
    }
    declared
}
