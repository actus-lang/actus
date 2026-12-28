//! REQ-MOD-0022: the facts of the unit under analysis that the checks of the
//! whole program read (ADR-0149).

use std::collections::BTreeMap;

use crate::ast::{
    DeclarationId, EnumPayload, Expr, GenericParam, MetaAttribute, Node, OwnerBody, PerformDecl,
    Program, Repr, ReturnAccess, Role, StructField, StructFieldRole, TopLevelDecl, TypeName,
    VerbDecl,
};
use crate::lexer::SourceSpan;

use super::Analyzer;
use crate::semantic::UnitFacts;
use crate::semantic::program_facts::{
    Body, BodyContracts, Call, CostPlan, DropContract, ForeignViewCheck, PathContract, Storage,
    TypeShape, UnclaimedVerb, identity_key,
};
use crate::semantic::resolutions::{CallableId, Callee};
use crate::semantic::types::canonical_type_name;

/// The calls that each body of a unit makes, in source order.
type CallsOfBodies = BTreeMap<CallableId, Vec<Call>>;

/// The types and shapes of the structs and enums that a unit knows.
#[derive(Default)]
struct UnitTypes {
    shapes: Vec<TypeShape>,
    /// Those without type parameters, and where each is declared.
    declared: Vec<(TypeName, SourceSpan)>,
}

impl Analyzer {
    /// REQ-MOD-0022: the bodies that `program` defines, with the owners that
    /// end in each and the calls it makes; the drop contracts it performs; and
    /// the parts of the types it knows. A verb it imports contributes nothing:
    /// its facts come from the unit that defines it.
    pub(in crate::semantic::analyzer) fn unit_facts(&self, program: &Program) -> UnitFacts {
        let mut calls = self.calls_of_bodies(program);
        let mut bodies = Vec::new();
        let mut contracts = Vec::new();
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => {
                    bodies.push(self.verb_body(verb, &mut calls));
                }
                TopLevelDecl::Perform(perform) if !perform.module_import => {
                    for method in &perform.methods {
                        bodies.push(self.performed_body(perform, method, &mut calls));
                    }
                    contracts.extend(self.drop_contract(perform));
                }
                _ => {}
            }
        }
        let types = self.unit_types();
        let outside = |(owner, _): &&(Option<String>, TypeName)| owner.is_none();
        let held = self.held_types.iter().filter(outside).map(|(_, held)| held.clone());
        let (held, declared) = (held.collect(), types.declared);
        let foreign = self.foreign_functions(program);
        let unclaimed = unclaimed_verbs(program);
        UnitFacts { bodies, contracts, types: types.shapes, declared, held, foreign, unclaimed }
    }

    /// The C functions that `program` declares and that may give a view.
    /// REQ-VIEW-0116
    fn foreign_functions(&self, program: &Program) -> Vec<CallableId> {
        let functions = program.declarations.iter().filter_map(|declaration| match declaration {
            TopLevelDecl::ExternalVerb(verb) if !verb.module_import && verb.abi.is_some() => {
                let gives_view = self.may_give_view(verb.return_type.as_ref(), &[]);
                gives_view.then(|| CallableId::of_verb(verb.identity, None)).flatten()
            }
            _ => None,
        });
        functions.collect()
    }

    /// What the body `name` at `span` costs without its releases, when it declares `meta bounded`.
    fn budget_of(&self, name: &str, span: SourceSpan) -> Option<CostPlan> {
        let budgets = self.budgets.borrow();
        let own = budgets.iter().find(|((body, at), _)| body == name && *at == span);
        own.map(|(_, plan)| plan.clone())
    }

    /// What of the body `name` at `span` depends on the foreign views of the program.
    fn foreign_view_checks_of(&self, name: &str, span: SourceSpan) -> Vec<ForeignViewCheck> {
        let checks = self.foreign_view_checks.borrow();
        let own = checks.iter().filter(|(body, _)| body.name == name && body.span == span);
        own.map(|(_, check)| check.clone()).collect()
    }

    /// The calls of every body of `program`, in the order in which the source writes them, as the
    /// records of the body name their callees. An action of the language enters no body.
    ///
    /// A contract is proven of the calls that are found here, so a body or a call without its record
    /// is a fault of the compiler that ends every build, not only one with debug assertions.
    /// REQ-CG-0091, REQ-CG-0093, REQ-CG-0095, REQ-EFF-0004
    fn calls_of_bodies(&self, program: &Program) -> CallsOfBodies {
        let mut calls = CallsOfBodies::new();
        for owner in program.owners().filter(|owner| is_entered(&owner.body)) {
            let (body, named) = self.recording.kept_body(owner.id).unwrap_or_else(|| {
                panic!("internal compiler error: the body `{}` has no records", owner.name)
            });
            let mut found = Vec::new();
            owner.for_each_node(|node| {
                let Node::Expression(expression @ Expr::Call { callee: written, .. }) = node else {
                    return;
                };
                let callee = named.callee_of(expression.id()).unwrap_or_else(|| {
                    let body = &owner.name;
                    panic!(
                        "internal compiler error: no record says what `{written}` in `{body}` names"
                    )
                });
                found.extend(self.call_of(callee, written, expression.span()));
            });
            found.sort_by_key(|call| call.span.start);
            calls.insert(body.clone(), found);
        }
        calls
    }

    /// The call at `span` that writes `written` and names `callee`; `None` for an action of the
    /// language.
    fn call_of(&self, callee: &Callee, written: &str, span: SourceSpan) -> Option<Call> {
        let arguments = match callee {
            Callee::Language(_) => return None,
            Callee::Callable(CallableId::Verb { type_arguments, .. }) => {
                type_arguments.iter().map(|held| self.spelled(*held, span)).collect()
            }
            _ => Vec::new(),
        };
        let spelling = written.split_once('[').map_or(written, |(verb, _)| verb).to_owned();
        Some(Call { callee: callee.clone(), spelling, arguments, span })
    }

    /// REQ-CG-0089: the method `method` that `perform`, which the analysis accepted, performs.
    fn performed_id(&self, perform: &PerformDecl, method: &str) -> CallableId {
        self.performer(&perform.target)
            .and_then(|target| CallableId::performed(perform, method, target))
            .expect("a performance that was accepted names a role and a type")
    }

    /// The drop contract that `perform` is, if it is one.
    fn drop_contract(&self, perform: &PerformDecl) -> Option<DropContract> {
        perform.is_drop_contract().then(|| DropContract {
            target: identity_key(&perform.target),
            spelling: canonical_type_name(&perform.target),
            body: self.performed_id(perform, "drop"),
        })
    }

    fn verb_body(&self, verb: &VerbDecl, calls: &mut CallsOfBodies) -> Body {
        let id = CallableId::of_verb(verb.identity, verb.instance.as_ref())
            .expect("a verb with a body is a declaration of its module");
        let owner = (!verb.generic_parameters.is_empty()).then_some(verb.name.as_str());
        let returned = verb
            .return_type
            .as_ref()
            .filter(|returned| owner.is_some() && returned.access == ReturnAccess::Abs);
        let view = returned
            .map(|returned| TypeName { reference_role: Some(Role::Abs), ..returned.ty.clone() });
        Body {
            calls: calls.remove(&id).expect("a body of the unit was judged"),
            id,
            span: verb.span,
            spelling: None,
            path_contracts: path_contracts(&verb.metadata),
            contracts: body_contracts(&verb.metadata),
            budget: self.budget_of(&verb.name, verb.span),
            parameters: verb.generic_parameters.clone(),
            owned: self.owned_places(verb),
            releases: self.releases_of(&verb.name, verb.span),
            held: self.held_by(owner).into_iter().chain(view).collect(),
            gives_view: self.may_give_view(verb.return_type.as_ref(), &verb.generic_parameters),
            foreign_view_checks: self.foreign_view_checks_of(&verb.name, verb.span),
        }
    }

    /// The places of the type parameters of `verb` whose participant it owns or lends with `ins`.
    /// REQ-OWN-0129
    fn owned_places(&self, verb: &VerbDecl) -> Vec<usize> {
        let is_owned = |parameter: &GenericParam| {
            self.owned_parameters.contains(&(verb.name.clone(), parameter.name.clone()))
        };
        let parameters = verb.generic_parameters.iter().enumerate();
        parameters.filter(|(_, one)| is_owned(one)).map(|(place, _)| place).collect()
    }

    fn performed_body(
        &self,
        perform: &PerformDecl,
        method: &VerbDecl,
        calls: &mut CallsOfBodies,
    ) -> Body {
        let id = self.performed_id(perform, &method.name);
        let target = canonical_type_name(&perform.target);
        let role = &perform.role_name;
        Body {
            calls: calls.remove(&id).expect("a body of the unit was judged"),
            id,
            span: method.span,
            spelling: Some(format!("`{target}`'s `{role}::{}`", method.name)),
            path_contracts: path_contracts(&method.metadata),
            contracts: body_contracts(&method.metadata),
            budget: self.budget_of(&method.name, method.span),
            parameters: Vec::new(),
            owned: Vec::new(),
            releases: self.releases_of(&method.name, method.span),
            held: Vec::new(),
            gives_view: self.may_give_view(method.return_type.as_ref(), &[]),
            foreign_view_checks: self.foreign_view_checks_of(&method.name, method.span),
        }
    }

    /// The types that the generic verb `owner` writes or makes.
    fn held_by(&self, owner: Option<&str>) -> Vec<TypeName> {
        let held =
            self.held_types.iter().filter(|(verb, _)| owner.is_some() && verb.as_deref() == owner);
        held.map(|(_, type_name)| type_name.clone()).collect()
    }

    /// Every struct and enum the unit declares or imports. A type the compiler
    /// declares itself has no identity; its parts are its type arguments.
    fn unit_types(&self) -> UnitTypes {
        let mut types = UnitTypes::default();
        for definition in self.struct_types.values() {
            let Some(identity) = definition.identity else { continue };
            let stored = |field: &StructField| match field.role {
                StructFieldRole::Value | StructFieldRole::Erg => field.ty.clone(),
                StructFieldRole::Abs | StructFieldRole::Ins => {
                    TypeName { reference_role: Some(Role::Abs), ..field.ty.clone() }
                }
            };
            let owned = definition.fields.iter().filter(|field| {
                matches!(field.role, StructFieldRole::Value | StructFieldRole::Erg)
            });
            let parts = owned.map(|field| field.ty.clone()).collect();
            let repr = definition.repr();
            let storage = Storage::Fields {
                parts: definition.fields.iter().map(stored).collect(),
                packed: repr.is_some_and(Repr::is_packed),
                alignment: repr.and_then(Repr::alignment).unwrap_or(1),
            };
            let parameters = definition.generic_parameters.clone();
            types.add((identity, &definition.name, definition.span), parameters, parts, storage);
        }
        for definition in self.enum_types.values() {
            let Some(identity) = definition.identity else { continue };
            let payloads = definition.variants.iter().map(|variant| match &variant.payload {
                EnumPayload::Unit => Vec::new(),
                EnumPayload::Tuple(types) => types.clone(),
                EnumPayload::Struct(fields) => {
                    fields.iter().map(|field| field.ty.clone()).collect::<Vec<_>>()
                }
            });
            let payloads = payloads.collect::<Vec<_>>();
            let parameters = definition.generic_parameters.clone();
            let named = (identity, definition.name.as_str(), definition.span);
            types.add(named, parameters, payloads.concat(), Storage::Variants(payloads));
        }
        for definition in self.pack_types.values() {
            let Some(identity) = definition.identity else { continue };
            let parts = vec![definition.storage.type_name().clone()];
            let storage = Storage::Fields { parts, packed: false, alignment: 1 };
            let named = (identity, definition.name.as_str(), definition.span);
            types.add(named, Vec::new(), Vec::new(), storage);
        }
        types.shapes.sort_by(|left, right| left.declaration.cmp(&right.declaration));
        types.declared.sort_by_key(|(_, span)| span.start);
        types
    }
}

impl UnitTypes {
    fn add(
        &mut self,
        (identity, name, span): (DeclarationId, &str, SourceSpan),
        parameters: Vec<GenericParam>,
        parts: Vec<TypeName>,
        storage: Storage,
    ) {
        if parameters.is_empty() {
            let type_name = TypeName::resolved_id(identity, name, Vec::new(), None, span);
            self.declared.push((type_name, span));
        }
        let declaration = identity.canonical_key().to_owned();
        self.shapes.push(TypeShape { declaration, parameters, parts, storage });
    }
}

/// Whether a call of the unit enters `owner` and the analysis of the unit judges it. A constant and
/// a pack have no body that is called, and what another module performs is judged with that module.
fn is_entered(owner: &OwnerBody<'_>) -> bool {
    match owner {
        OwnerBody::Verb(_) => true,
        OwnerBody::Method { perform, .. } => !perform.module_import,
        OwnerBody::Constant(_) | OwnerBody::Pack(_) => false,
    }
}

/// The verbs of other modules and of C that `program` declares without `meta stack_limit`.
/// REQ-EFF-0012
fn unclaimed_verbs(program: &Program) -> Vec<UnclaimedVerb> {
    let verbs = program.declarations.iter().filter_map(|declaration| {
        let TopLevelDecl::ExternalVerb(verb) = declaration else { return None };
        let native = verb.unsafe_boundary;
        let claims = path_contracts(&verb.metadata).contains(&PathContract::StackLimit);
        let id = CallableId::of_verb(verb.identity, verb.instance.as_ref())?;
        (!claims && (native || verb.module_import)).then_some(UnclaimedVerb { id, native })
    });
    verbs.collect()
}

/// The contracts among `metadata` that no path of calls may return to.
fn path_contracts(metadata: &[MetaAttribute]) -> Vec<PathContract> {
    let contracts = metadata.iter().filter_map(|attribute| match attribute {
        MetaAttribute::Bounded(_) => Some(PathContract::Bounded),
        MetaAttribute::StackLimit(_) => Some(PathContract::StackLimit),
        MetaAttribute::Realtime => Some(PathContract::Realtime),
        _ => None,
    });
    contracts.collect()
}

/// The contracts among `metadata` that hold for every action of a body.
fn body_contracts(metadata: &[MetaAttribute]) -> BodyContracts {
    BodyContracts {
        effects: metadata
            .iter()
            .filter_map(|one| match one {
                MetaAttribute::Effect(effect) => Some(*effect),
                _ => None,
            })
            .collect(),
        capabilities: metadata
            .iter()
            .filter_map(|one| match one {
                MetaAttribute::Capability(capability) => Some(*capability),
                _ => None,
            })
            .collect(),
        deterministic: metadata.iter().any(|one| matches!(one, MetaAttribute::Deterministic)),
        realtime: metadata.iter().any(|one| matches!(one, MetaAttribute::Realtime)),
        bounded: metadata.iter().find_map(|one| match one {
            MetaAttribute::Bounded(contract) => Some(contract.clone()),
            _ => None,
        }),
    }
}
