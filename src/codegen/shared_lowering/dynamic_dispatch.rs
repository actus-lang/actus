//! The dynamic dispatch tables of the shared lowering (ADR-0017,
//! REQ-CG-0012): which concrete types perform each role, the vtable of each
//! pair, the slot of each role method, and which parameters take an
//! `abs dynamic` role object. They are built once per program from the
//! declarations, so every call and every object built from a concrete value
//! agrees on the symbol and the slot order of a vtable.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DispatchMode, Param, PerformDecl, Program, TopLevelDecl, VerbDecl};

use super::declarations::DeclarationInputs;
use super::{BackendLayoutProvider, BackendPassingMode, BackendSignature, SymbolIdentity};

/// A performance of a role method with the namespace its symbol lives in.
pub(super) struct Performer<'a> {
    pub(super) perform: &'a PerformDecl,
    pub(super) method: &'a VerbDecl,
    pub(super) signature: &'a BackendSignature,
    pub(super) namespace: &'a str,
}

/// The vtable of a role for one concrete type.
pub(crate) struct VtableSpec {
    pub(crate) symbol: SymbolIdentity,
    /// The performances of the role methods in the canonical slot order.
    pub(crate) slots: Vec<SymbolIdentity>,
    /// Whether every slot takes the object by address, which a data pointer
    /// can stand for. A receiver that is a scalar is passed by value.
    pub(crate) receiver_by_address: bool,
}

/// The function whose signature types the indirect call of a role method.
pub(crate) struct CarrierSpec {
    /// The name of the performance as a callee (`method@type`), under which
    /// the declarations hold its parameter modes and its result.
    pub(crate) callee: String,
    pub(crate) symbol: SymbolIdentity,
    pub(crate) slot: u32,
}

#[derive(Default)]
pub(crate) struct DynamicDispatch {
    parameter_roles: BTreeMap<String, Vec<Option<String>>>,
    vtables: BTreeMap<(String, String), VtableSpec>,
    carriers: BTreeMap<(String, String), CarrierSpec>,
}

impl DynamicDispatch {
    /// REQ-CG-0012: the vtables of the performances of the unit and of its
    /// context, and the dynamic parameters of its verbs and of the verbs it
    /// takes from other modules.
    pub(super) fn from_declarations(
        namespace: &str,
        program: &Program,
        performance_context: Option<(&str, &Program)>,
        inputs: &DeclarationInputs<'_>,
        layouts: &impl BackendLayoutProvider,
    ) -> Self {
        let own = inputs.performances.iter().zip(&inputs.performance_signatures).map(
            |((perform, method), signature)| Performer {
                perform,
                method,
                signature,
                namespace: perform.module_import_namespace.as_deref().unwrap_or(namespace),
            },
        );
        let context_namespace = performance_context.map_or(namespace, |(context, _)| context);
        let context =
            inputs.context_performances.iter().zip(&inputs.context_performance_signatures).map(
                |((perform, method), signature)| Performer {
                    perform,
                    method,
                    signature,
                    namespace: context_namespace,
                },
            );
        let performers = own.chain(context).collect::<Vec<_>>();
        let programs = std::iter::once(program)
            .chain(performance_context.map(|(_, context)| context))
            .collect::<Vec<_>>();
        let mut dispatch = Self::new(&performers, &programs, layouts);
        for verb in &inputs.verbs {
            dispatch.register_callee(&verb.name, &verb.params);
        }
        // A verb of another module is declared here as an external one.
        for external in &inputs.externals {
            dispatch.register_callee(&external.name, &external.params);
        }
        dispatch
    }

    /// REQ-CG-0012: the vtables and carriers of the performances in
    /// `performers`; the methods of each role come from its declaration in
    /// `programs`, or are the methods every performer has.
    pub(super) fn new(
        performers: &[Performer<'_>],
        programs: &[&Program],
        layouts: &impl BackendLayoutProvider,
    ) -> Self {
        let role_methods = role_method_names(performers, programs);
        let mut groups: BTreeMap<(String, String), Vec<&Performer<'_>>> = BTreeMap::new();
        for performer in performers {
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
        let receiver_by_address = slots.iter().all(|performer| {
            matches!(
                performer.signature.parameters.first().map(|parameter| &parameter.passing),
                Some(BackendPassingMode::Borrowed { .. })
            )
        });
        for (index, performer) in slots.iter().enumerate() {
            if receiver_by_address {
                self.carriers.entry((role.to_owned(), performer.method.name.clone())).or_insert(
                    CarrierSpec {
                        callee: super::receiver_calls::performance_callee(
                            &performer.perform.target.canonical_lookup_key(),
                            &performer.method.name,
                        ),
                        symbol: performer.signature.symbol.clone(),
                        slot: index as u32,
                    },
                );
            }
        }
        let slots = slots.iter().map(|performer| performer.signature.symbol.clone()).collect();
        self.vtables
            .insert((role.to_owned(), target), VtableSpec { symbol, slots, receiver_by_address });
    }

    /// The role of each of `parameters` that takes a dynamic object, as the
    /// callee `name` is called.
    pub(super) fn register_callee(&mut self, name: &str, parameters: &[Param]) {
        if parameters.iter().any(|parameter| parameter.dispatch == DispatchMode::Dynamic) {
            let roles = parameters
                .iter()
                .map(|parameter| {
                    (parameter.dispatch == DispatchMode::Dynamic)
                        .then(|| plain_role(&parameter.ty.name).to_owned())
                })
                .collect();
            self.parameter_roles.insert(name.to_owned(), roles);
        }
    }

    /// The role each parameter of the callee `name` takes as a dynamic
    /// object, `None` for a parameter that is not one.
    pub(crate) fn parameter_roles(&self, name: &str) -> &[Option<String>] {
        self.parameter_roles.get(name).map_or(&[], Vec::as_slice)
    }

    /// The vtable of `role` for the type of the key `target` (`BackendLayoutProvider::type_key`).
    pub(crate) fn vtable(&self, role: &str, target: &str) -> Option<&VtableSpec> {
        self.vtables.get(&(plain_role(role).to_owned(), target.to_owned()))
    }

    pub(crate) fn carrier(&self, role: &str, method: &str) -> Option<&CarrierSpec> {
        self.carriers.get(&(plain_role(role).to_owned(), method.to_owned()))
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
    programs: &[&Program],
) -> BTreeMap<String, BTreeSet<String>> {
    let mut declared: BTreeMap<String, BTreeSet<String>> = programs
        .iter()
        .flat_map(|program| program.declarations.iter())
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
