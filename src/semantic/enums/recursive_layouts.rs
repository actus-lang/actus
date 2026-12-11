//! The check that a struct or an enum does not hold a value of its own type in place
//! (REQ-TYPE-0003, `E1044`, ADR-0046 section 4).
//!
//! A declaration holds in place every field that is not a view and every payload that is not
//! a view, and, of each generic type it holds in place, the type arguments whose parameters
//! that type holds in place. `Option[S]`, `Result[S, E]` and `Array[S, N]` hold `S` in place;
//! `Option[abs S]`, `Array[abs S, N]` and an `abs` field hold an address. A declaration that
//! holds itself in place, directly or through other declarations, has no finite layout.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    DeclarationId, EnumPayload, GenericParam, GenericParamKind, Role, StructFieldRole, TypeName,
};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{BoxedFormError, SemanticError, SemanticErrorKind};

/// A type a declaration holds: in place, or as a view (an `abs` or `ins` field, or a type
/// written with `abs` or `ins`).
struct Member {
    type_name: TypeName,
    in_place: bool,
}

/// The walk of what each declaration holds in place, by declaration key.
struct LayoutWalk<'a> {
    analyzer: &'a Analyzer,
    /// The declarations whose members are being walked, outermost first.
    open: Vec<String>,
    /// The declarations whose members were walked and close no cycle.
    finished: BTreeSet<String>,
    /// For each declaration, whether it holds each of its type parameters in place.
    held_parameters: BTreeMap<String, Vec<bool>>,
    /// Whether the contents of a box count as held in place.
    through_boxes: bool,
}

impl<'a> LayoutWalk<'a> {
    fn new(analyzer: &'a Analyzer, through_boxes: bool) -> Self {
        Self {
            analyzer,
            open: Vec::new(),
            finished: BTreeSet::new(),
            held_parameters: BTreeMap::new(),
            through_boxes,
        }
    }
}

impl Analyzer {
    /// REQ-TYPE-0003, REQ-OWN-0028, BUG-0231, BUG-0232: a struct or an enum that holds itself in
    /// place, directly, through the type arguments of `Option`, `Result` or a generic type of
    /// the program, or through other declarations, is rejected. The declarations are walked in
    /// the order of their keys and the message names the declaration at which the cycle
    /// closes, at its declaration, so one program always reports the same type.
    pub(in crate::semantic) fn validate_recursive_types(&self) -> Result<(), SemanticError> {
        let mut keys = self.struct_types.keys().chain(self.enum_types.keys()).collect::<Vec<_>>();
        keys.sort_unstable();
        keys.dedup();
        let mut walk = LayoutWalk::new(self, true);
        for key in keys {
            if let Some(cycle) = walk.declaration(key) {
                let span = self.declaration_span(&cycle);
                return Err(SemanticError { span, kind: self.recursive_type(cycle) });
            }
        }
        Ok(())
    }

    /// REQ-TYPE-0003, REQ-STD-0021: why the type `name`, which holds itself, is rejected. It has
    /// no finite size, or, when a box is on every way to itself, its release has no fixed depth.
    fn recursive_type(&self, name: String) -> SemanticErrorKind {
        if LayoutWalk::new(self, false).declaration(&name) == Some(name.clone()) {
            return SemanticErrorKind::RecursiveType { name };
        }
        SemanticErrorKind::Boxed(BoxedFormError::HoldsItself { type_name: name })
    }

    fn declaration_span(&self, key: &str) -> SourceSpan {
        self.struct_types
            .get(key)
            .map(|definition| definition.span)
            .or_else(|| self.enum_types.get(key).map(|definition| definition.span))
            .unwrap_or(SourceSpan::new(0, 0))
    }

    /// REQ-TYPE-0003, BUG-0232: the key of the struct or enum that `type_name` names, compared
    /// by canonical identity (ADR-0108, ADR-0141). A type parameter names no declaration, so a
    /// parameter spelled like a program type, such as the `T` and `E` of `Result[T, E]`, is
    /// never taken for that type, and a type of another module is found by its declared key.
    fn declaration_named_by(&self, type_name: &TypeName) -> Option<String> {
        let declared = type_name.name.clone();
        let names = |identity: Option<DeclarationId>| match (identity, type_name.resolved) {
            (Some(declaration), Some(named)) => declaration == named,
            _ => true,
        };
        let structure = self.struct_types.get(&declared).is_some_and(|found| names(found.identity));
        let enumeration = self.enum_types.get(&declared).is_some_and(|found| names(found.identity));
        (structure || enumeration).then_some(declared)
    }

    /// The type parameters of the declaration `key` and the types its fields or payloads hold,
    /// in declaration order.
    fn layout_members(&self, key: &str) -> (Vec<GenericParam>, Vec<Member>) {
        if let Some(definition) = self.struct_types.get(key) {
            let members = definition.fields.iter().map(|field| Member {
                type_name: field.ty.clone(),
                in_place: !matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins)
                    && !is_view(&field.ty),
            });
            return (definition.generic_parameters.clone(), members.collect());
        }
        let Some(definition) = self.enum_types.get(key) else { return (Vec::new(), Vec::new()) };
        let members = definition.variants.iter().flat_map(|variant| match &variant.payload {
            EnumPayload::Unit => Vec::new(),
            EnumPayload::Tuple(types) => types.clone(),
            EnumPayload::Struct(fields) => fields.iter().map(|field| field.ty.clone()).collect(),
        });
        let members = members.map(|type_name| Member { in_place: !is_view(&type_name), type_name });
        (definition.generic_parameters.clone(), members.collect())
    }
}

/// Whether `type_name` is written with a view role, so a value holds its address only.
fn is_view(type_name: &TypeName) -> bool {
    matches!(type_name.reference_role, Some(Role::Abs | Role::Ins))
}

impl LayoutWalk<'_> {
    /// REQ-TYPE-0003: the element type of a fixed array `Array[T, N]`, which holds its `N`
    /// elements in place. REQ-STD-0021: the contents of a box count as held in place, because
    /// the release of the box ends them and a release has a static depth.
    fn held_element<'t>(&self, type_name: &'t TypeName) -> Option<&'t TypeName> {
        match type_name.arguments.as_slice() {
            [element, _] if type_name.name == "Array" => Some(element),
            _ => type_name.boxed_contents().filter(|_| self.through_boxes),
        }
    }

    /// Walks what the declaration `key` holds; returns the declaration at which a cycle closes.
    fn declaration(&mut self, key: &str) -> Option<String> {
        if self.finished.contains(key) {
            return None;
        }
        if self.open.iter().any(|open| open == key) {
            return Some(key.to_owned());
        }
        self.open.push(key.to_owned());
        let (_, members) = self.analyzer.layout_members(key);
        for member in members {
            let cycle = if member.in_place {
                self.held_in_place(&member.type_name)
            } else {
                self.viewed(&member.type_name)
            };
            if cycle.is_some() {
                return cycle;
            }
        }
        self.open.pop();
        self.finished.insert(key.to_owned());
        None
    }

    /// A field or payload that is a view of a declaration still names it: it closes a cycle
    /// through that declaration as before, but its type arguments are behind the address and
    /// are not walked (`abs next: Option[Node]` holds no `Node`).
    fn viewed(&mut self, type_name: &TypeName) -> Option<String> {
        let key = self.analyzer.declaration_named_by(type_name)?;
        self.declaration(&key)
    }

    /// REQ-TYPE-0003, BUG-0231: walks a type held in place: the declaration it names, and each
    /// type argument whose parameter that declaration holds in place, or the element type of
    /// a fixed array. This is the walk of the
    /// declaration with the arguments substituted for its parameters: `Option[S]` holds `S`,
    /// `Option[abs S]` holds an address.
    fn held_in_place(&mut self, type_name: &TypeName) -> Option<String> {
        if is_view(type_name) {
            return None;
        }
        let Some(key) = self.analyzer.declaration_named_by(type_name) else {
            return self.held_element(type_name).and_then(|element| self.held_in_place(element));
        };
        if let Some(cycle) = self.declaration(&key) {
            return Some(cycle);
        }
        let held = self.held_parameters(&key);
        let arguments = type_name.arguments.iter().zip(held);
        for argument in arguments.filter_map(|(argument, held)| held.then_some(argument)) {
            if let Some(cycle) = self.held_in_place(argument) {
                return Some(cycle);
            }
        }
        None
    }

    /// Whether the declaration `key` holds each of its type parameters in place. While it is
    /// computed it counts as holding none; a declaration that reaches itself this way holds
    /// itself in place and is rejected by `declaration` whatever its parameters.
    fn held_parameters(&mut self, key: &str) -> Vec<bool> {
        if let Some(held) = self.held_parameters.get(key) {
            return held.clone();
        }
        let (parameters, members) = self.analyzer.layout_members(key);
        self.held_parameters.insert(key.to_owned(), vec![false; parameters.len()]);
        let mut held = vec![false; parameters.len()];
        for member in members.iter().filter(|member| member.in_place) {
            self.mark_held_parameters(&member.type_name, &parameters, &mut held);
        }
        self.held_parameters.insert(key.to_owned(), held.clone());
        held
    }

    /// Marks the `parameters` that `type_name`, held in place, holds in place.
    fn mark_held_parameters(
        &mut self,
        type_name: &TypeName,
        parameters: &[GenericParam],
        held: &mut [bool],
    ) {
        if is_view(type_name) {
            return;
        }
        let parameter = parameters.iter().position(|parameter| {
            matches!(parameter.kind, GenericParamKind::Type) && parameter.name == type_name.name
        });
        if let Some(index) = parameter.filter(|_| type_name.arguments.is_empty()) {
            held[index] = true;
            return;
        }
        let Some(key) = self.analyzer.declaration_named_by(type_name) else {
            if let Some(element) = self.held_element(type_name) {
                self.mark_held_parameters(element, parameters, held);
            }
            return;
        };
        let callee = self.held_parameters(&key);
        for (argument, _) in type_name.arguments.iter().zip(callee).filter(|(_, held)| *held) {
            self.mark_held_parameters(argument, parameters, held);
        }
    }
}
