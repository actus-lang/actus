//! The types that the normalization of a contextual `Ok` or `Err` knows before analysis: the
//! declared type of a binding, the return type of the verb or role method that a binding's
//! initializer calls, the declared type of a struct field, and the type of a payload slot
//! (REQ-TYPE-0015, REQ-CG-0015, BUG-0227). A type that depends on a generic parameter which neither the call's generic
//! arguments nor the types of its arguments settle is not known, and the place keeps no
//! expected type, as before.

use std::collections::BTreeMap;

use crate::ast::{
    Argument, EnumDef, Expr, GenericParam, LanguageEnum, Param, Pattern, Program, ReturnType,
    StructDef, TopLevelDecl, TypeName, VerbDecl, builtin_enum_definitions,
};
use crate::codegen::generic::canonical_type_name;
use crate::semantic::{argument_names, declared_slots, slots_stood_for, sub_patterns};

/// What a verb or a role method takes and gives, as its declaration writes it.
struct Signature {
    parameters: Vec<(String, TypeName)>,
    generic_parameters: Vec<String>,
    return_type: Option<TypeName>,
}

impl Signature {
    fn new(generic: &[GenericParam], parameters: &[Param], returns: Option<&ReturnType>) -> Self {
        Self {
            parameters: parameters
                .iter()
                .map(|parameter| (parameter.name.clone(), parameter.ty.clone()))
                .collect(),
            generic_parameters: generic.iter().map(|parameter| parameter.name.clone()).collect(),
            return_type: returns.map(|return_type| return_type.ty.clone()),
        }
    }
}

/// The declarations of a program that give a place or a value its type: the verbs, the
/// methods that a `perform` gives a type and those that a role declares, by name, the structs
/// and the enums. `bounds` holds the roles of every type parameter of the verb whose body is
/// looked at (`enter_verb`).
pub(super) struct KnownTypes {
    verbs: BTreeMap<String, Signature>,
    methods: BTreeMap<String, Vec<(TypeName, Signature)>>,
    role_methods: BTreeMap<String, Vec<(String, Signature)>>,
    bounds: BTreeMap<String, Vec<String>>,
    structs: BTreeMap<String, StructDef>,
    enums: BTreeMap<String, EnumDef>,
}

impl KnownTypes {
    pub(super) fn collect(program: &Program) -> Self {
        let enums = builtin_enum_definitions();
        let mut known = Self {
            verbs: BTreeMap::new(),
            methods: BTreeMap::new(),
            role_methods: BTreeMap::new(),
            bounds: BTreeMap::new(),
            structs: BTreeMap::new(),
            enums: enums.into_iter().map(|made| (made.name.clone(), made)).collect(),
        };
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => {
                    let signature = Signature::new(
                        &verb.generic_parameters,
                        &verb.params,
                        verb.return_type.as_ref(),
                    );
                    known.verbs.insert(verb.name.clone(), signature);
                }
                TopLevelDecl::ExternalVerb(verb) => {
                    let signature = Signature::new(
                        &verb.generic_parameters,
                        &verb.params,
                        verb.return_type.as_ref(),
                    );
                    known.verbs.insert(verb.name.clone(), signature);
                }
                TopLevelDecl::Perform(perform) => known.collect_methods(perform),
                TopLevelDecl::Role(role) => {
                    for method in &role.methods {
                        let signature =
                            Signature::new(&[], &method.params, method.return_type.as_ref());
                        let declared = known.role_methods.entry(method.name.clone()).or_default();
                        declared.push((role.name.clone(), signature));
                    }
                }
                TopLevelDecl::Enum(enumeration) => {
                    known.enums.insert(enumeration.name.clone(), enumeration.clone());
                }
                TopLevelDecl::Struct(structure) => {
                    known.structs.insert(structure.name.clone(), structure.clone());
                }
                _ => {}
            }
        }
        known
    }

    /// Makes the type parameters of `verb` known, whose body is looked at next: a receiver of the
    /// type of one performs the roles that bound it.
    /// REQ-CG-0015
    pub(super) fn enter_verb(&mut self, verb: &VerbDecl) {
        let bounds = |parameter: &GenericParam| {
            let roles = parameter.bounds.iter().map(|role| role.name.clone()).collect();
            (parameter.name.clone(), roles)
        };
        self.bounds = verb.generic_parameters.iter().map(bounds).collect();
    }

    fn collect_methods(&mut self, perform: &crate::ast::PerformDecl) {
        for method in &perform.methods {
            let signature = Signature::new(
                &method.generic_parameters,
                &method.params,
                method.return_type.as_ref(),
            );
            let methods = self.methods.entry(method.name.clone()).or_default();
            methods.push((perform.target.clone(), signature));
        }
    }

    /// The parameters of the verb or role method that a call of `callee` calls, by name, with the type each
    /// takes in this call: a generic parameter is bound by the call's explicit generic arguments
    /// or, without them, by the types of its arguments. A parameter whose type still names an
    /// unbound generic parameter has no known type.
    /// REQ-CG-0015, BUG-0238
    pub(super) fn call_parameters(
        &self,
        callee: &str,
        generic_arguments: &[TypeName],
        arguments: &[Argument],
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<Vec<(String, Option<TypeName>)>> {
        let signature = self.called_signature(callee, generic_arguments, arguments, locals)?;
        let bindings = self.generic_bindings(signature, generic_arguments, arguments, locals);
        Some(
            signature
                .parameters
                .iter()
                .map(|(name, declared)| {
                    (name.clone(), settled(declared, &bindings, &signature.generic_parameters))
                })
                .collect(),
        )
    }

    /// The type of `expression` where the declarations settle it: a binding that `locals`
    /// knows, a field of a struct, a call of a verb or of a role method, a struct literal, a
    /// constructor, an integer or `Bool` literal and a conditional value.
    pub(super) fn expression_type(
        &self,
        expression: &Expr,
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        match expression {
            Expr::Identifier { name, .. } => locals.get(name).cloned(),
            Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => {
                self.expression_type(expression, locals)
            }
            Expr::Try { expression, .. } => {
                let result = self.expression_type(expression, locals)?;
                (result.language_enum() == Some(LanguageEnum::Result))
                    .then(|| result.arguments.first().cloned())?
            }
            Expr::FieldAccess { object, field, .. } => {
                self.field_type(&self.expression_type(object, locals)?, field)
            }
            Expr::Index { target, .. } => element_type(&self.expression_type(target, locals)?),
            Expr::Call { resolved_type: Some(made), .. } if made.is_language_type("Array") => {
                Some(made.clone())
            }
            Expr::Call { callee, generic_arguments, arguments, .. } => {
                self.call_type(callee, generic_arguments, arguments, locals)
            }
            Expr::StructLit { name, type_arguments, resolved_type, span, .. } => {
                resolved_type.clone().or_else(|| {
                    Some(TypeName {
                        name: name.clone(),
                        arguments: type_arguments.clone(),
                        reference_role: None,
                        span: *span,
                        resolved: None,
                    })
                })
            }
            Expr::Constructor { enum_type, .. } => Some(enum_type.clone()),
            Expr::If { .. } | Expr::Case { .. } => self.conditional_type(expression, locals),
            Expr::Integer { suffix, span, .. } => {
                Some(TypeName::builtin(suffix.as_deref().unwrap_or("Int"), Vec::new(), None, *span))
            }
            Expr::BoolLiteral { span, .. } => {
                Some(TypeName::builtin("Bool", Vec::new(), None, *span))
            }
            _ => None,
        }
    }

    /// The declared type of `field` of the struct `owner`, or of the one a box holds, with the
    /// struct's generic parameters replaced by the arguments of `owner`.
    pub(super) fn field_type(&self, owner: &TypeName, field: &str) -> Option<TypeName> {
        let owner = owner.boxed_contents().unwrap_or(owner);
        let structure = self.structs.get(&owner.name)?;
        let declared = &structure.fields.iter().find(|candidate| candidate.name == field)?.ty;
        applied(declared, &structure.generic_parameters, &owner.arguments)
    }

    /// The return type of a call of `callee`: of the verb of that name, or of the role method of
    /// that name that the type of its `self` argument performs. The parser names a call with
    /// generic arguments after the type application, `wrap[Int]`, so the verb is the name before
    /// the brackets.
    fn call_type(
        &self,
        callee: &str,
        generic_arguments: &[TypeName],
        arguments: &[Argument],
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        let signature = self.called_signature(callee, generic_arguments, arguments, locals)?;
        let returned = self.signature_return(signature, generic_arguments, arguments, locals)?;
        let receiver = self.receiver_type(arguments, locals);
        let receiver = receiver.map(|receiver| ("Self".to_owned(), receiver));
        Some(substitute(&returned, &receiver.into_iter().collect()))
    }

    /// The verb of the name `callee`, or the role method of that name that the type of the `self`
    /// argument performs. A type parameter performs the roles that bound it, and a `dynamic` object
    /// the role that its type names, so two roles may declare methods of one name. A box that
    /// performs no role of its own lends its contents.
    /// REQ-CG-0015
    fn called_signature(
        &self,
        callee: &str,
        generic_arguments: &[TypeName],
        arguments: &[Argument],
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<&Signature> {
        if let Some(signature) = self.verbs.get(verb_name(callee, generic_arguments)) {
            return Some(signature);
        }
        let receiver = self.receiver_type(arguments, locals)?;
        self.performed(callee, &receiver)
            .or_else(|| self.performed(callee, receiver.boxed_contents()?))
            .or_else(|| {
                let dynamic = std::slice::from_ref(&receiver.name);
                let roles = self.bounds.get(&receiver.name).map_or(dynamic, Vec::as_slice);
                let mut declared = self.role_methods.get(callee)?.iter();
                declared.find(|(role, _)| roles.contains(role)).map(|(_, signature)| signature)
            })
    }

    /// The method `callee` that a `perform` gives the type `target`: `Option[Int]` and
    /// `Option[Bool]` are two types, and each may perform a role of its own.
    /// GitHub issue #351.
    /// REQ-CG-0015
    fn performed(&self, callee: &str, target: &TypeName) -> Option<&Signature> {
        let performer = TypeName { reference_role: None, ..target.clone() };
        let performer = canonical_type_name(&performer);
        let mut methods = self.methods.get(callee)?.iter();
        methods.find(|(owner, _)| canonical_type_name(owner) == performer).map(|(_, method)| method)
    }

    /// The type of the `self` argument among `arguments`.
    fn receiver_type(
        &self,
        arguments: &[Argument],
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        let named = arguments.iter().find(|argument| argument.name.as_deref() == Some("self"));
        self.expression_type(&named.or_else(|| arguments.first())?.expression, locals)
    }

    /// The type of the payload slot that each argument of the constructor of `variant` of
    /// `enum_type` stands for, in the order of `arguments`.
    /// REQ-TYPE-0015, REQ-CG-0015
    pub(super) fn constructed_payloads(
        &self,
        enum_type: &TypeName,
        variant: &str,
        arguments: &[Argument],
    ) -> Vec<Option<TypeName>> {
        self.payload_types(enum_type, variant, &argument_names(arguments))
    }

    /// Adds to `locals` the names that `pattern` binds in a value of the type `matched`, each
    /// with the type of the payload slot that it takes. A name whose slot is not known is no
    /// binding around the pattern either.
    /// REQ-TYPE-0015, REQ-CG-0015
    pub(super) fn bind_pattern(
        &self,
        pattern: &Pattern,
        matched: Option<&TypeName>,
        locals: &mut BTreeMap<String, TypeName>,
    ) {
        let Pattern::Variant { variant, payload, .. } = pattern else { return };
        let written = sub_patterns(payload);
        let names = written.iter().map(|item| item.name).collect::<Vec<_>>();
        let slots = match matched {
            Some(matched) => self.payload_types(matched, variant, &names),
            None => vec![None; written.len()],
        };
        for (item, slot) in written.iter().zip(slots) {
            match slot {
                Some(slot) => locals.insert(item.binding.name.clone(), slot),
                None => locals.remove(&item.binding.name),
            };
        }
    }

    /// The type of the payload slot of `variant` of `enum_type` that each of `written` stands
    /// for, with the generic parameters of the enum replaced by the arguments of `enum_type`.
    fn payload_types(
        &self,
        enum_type: &TypeName,
        variant: &str,
        written: &[Option<&str>],
    ) -> Vec<Option<TypeName>> {
        let enum_type = enum_type.boxed_contents().unwrap_or(enum_type);
        let declared = self.enums.get(&enum_type.name).and_then(|enumeration| {
            let variants = &enumeration.variants;
            Some((enumeration, variants.iter().find(|candidate| candidate.name == variant)?))
        });
        let Some((enumeration, variant)) = declared else { return vec![None; written.len()] };
        let slots = declared_slots(&variant.payload)
            .into_iter()
            .map(|(name, slot)| {
                (name, applied(slot, &enumeration.generic_parameters, &enum_type.arguments))
            })
            .collect::<Vec<_>>();
        let holding = slots
            .iter()
            .map(|(name, slot)| {
                (name.as_str(), !slot.as_ref().is_some_and(TypeName::holds_nothing))
            })
            .collect::<Vec<_>>();
        slots_stood_for(written.iter().copied(), &holding)
            .into_iter()
            .map(|place| slots.get(place?)?.1.clone())
            .collect()
    }

    /// The return type of `signature`, with its generic parameters bound by the explicit
    /// generic arguments of the call or, without them, by the types of its arguments.
    fn signature_return(
        &self,
        signature: &Signature,
        generic_arguments: &[TypeName],
        arguments: &[Argument],
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        let returned = signature.return_type.as_ref()?;
        let bindings = self.generic_bindings(signature, generic_arguments, arguments, locals);
        settled(returned, &bindings, &signature.generic_parameters)
    }

    /// The types that a call binds the generic parameters of `signature` to: its explicit
    /// generic arguments or, without them, the types of its arguments where they are known.
    fn generic_bindings(
        &self,
        signature: &Signature,
        generic_arguments: &[TypeName],
        arguments: &[Argument],
        locals: &BTreeMap<String, TypeName>,
    ) -> BTreeMap<String, TypeName> {
        let mut bindings = signature
            .generic_parameters
            .iter()
            .cloned()
            .zip(generic_arguments.iter().cloned())
            .collect::<BTreeMap<_, _>>();
        if generic_arguments.is_empty() {
            for (index, argument) in arguments.iter().enumerate() {
                let parameter = argument
                    .name
                    .as_ref()
                    .and_then(|name| signature.parameters.iter().find(|(known, _)| known == name))
                    .or_else(|| signature.parameters.get(index));
                let found = self.expression_type(&argument.expression, locals);
                if let (Some((_, pattern)), Some(found)) = (parameter, found) {
                    unify(pattern, &found, &signature.generic_parameters, &mut bindings);
                }
            }
        }
        bindings
    }
}

/// The type of an element of an array of the type `owner`, or of the one a box holds.
fn element_type(owner: &TypeName) -> Option<TypeName> {
    let owner = owner.boxed_contents().unwrap_or(owner);
    if !owner.is_language_type("Array") {
        return None;
    }
    owner.arguments.first().cloned()
}

/// The verb a call of `callee` names: the parser names a call with generic arguments after the
/// type application, `wrap[Int]`, so the verb is the name before the brackets.
fn verb_name<'a>(callee: &'a str, generic_arguments: &[TypeName]) -> &'a str {
    if generic_arguments.is_empty() {
        callee
    } else {
        callee.split_once('[').map_or(callee, |(verb, _)| verb)
    }
}

/// Binds the generic parameters that `pattern` names to the parts of `concrete` in their place;
/// a parameter keeps the first type it was bound to.
fn unify(
    pattern: &TypeName,
    concrete: &TypeName,
    generic_parameters: &[String],
    bindings: &mut BTreeMap<String, TypeName>,
) {
    if generic_parameters.contains(&pattern.name) {
        bindings.entry(pattern.name.clone()).or_insert_with(|| concrete.clone());
        return;
    }
    if pattern.name != concrete.name || pattern.arguments.len() != concrete.arguments.len() {
        return;
    }
    for (nested_pattern, nested_concrete) in pattern.arguments.iter().zip(&concrete.arguments) {
        unify(nested_pattern, nested_concrete, generic_parameters, bindings);
    }
}

/// `declared`, a type in the declaration of a struct or an enum with `parameters`, for the
/// arguments that a type of that declaration is written with.
fn applied(
    declared: &TypeName,
    parameters: &[GenericParam],
    arguments: &[TypeName],
) -> Option<TypeName> {
    let names = parameters.iter().map(|parameter| parameter.name.clone()).collect::<Vec<_>>();
    let bindings = names.iter().cloned().zip(arguments.iter().cloned()).collect();
    settled(declared, &bindings, &names)
}

/// `declared` with `bindings` in place of the generic parameters they bind, or `None` while a
/// generic parameter in it stays unbound. A bound parameter may be bound to a type that names a
/// generic parameter of the caller of the same name, `T` in `take[Result[T, Int]]`.
fn settled(
    declared: &TypeName,
    bindings: &BTreeMap<String, TypeName>,
    generic_parameters: &[String],
) -> Option<TypeName> {
    let unbound = generic_parameters
        .iter()
        .filter(|parameter| !bindings.contains_key(*parameter))
        .cloned()
        .collect::<Vec<_>>();
    (!mentions(declared, &unbound)).then(|| substitute(declared, bindings))
}

fn substitute(type_name: &TypeName, bindings: &BTreeMap<String, TypeName>) -> TypeName {
    if type_name.arguments.is_empty()
        && let Some(concrete) = bindings.get(&type_name.name)
    {
        return concrete.clone();
    }
    TypeName {
        arguments: type_name
            .arguments
            .iter()
            .map(|argument| substitute(argument, bindings))
            .collect(),
        ..type_name.clone()
    }
}

fn mentions(type_name: &TypeName, generic_parameters: &[String]) -> bool {
    generic_parameters.contains(&type_name.name)
        || type_name.arguments.iter().any(|argument| mentions(argument, generic_parameters))
}
