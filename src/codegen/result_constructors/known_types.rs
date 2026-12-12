//! The types that the normalization of a contextual `Ok` or `Err` knows before analysis: the
//! declared type of a binding, the return type of the verb or role method that a binding's
//! initializer calls, and the declared type of a struct field (REQ-TYPE-0015, REQ-CG-0015,
//! BUG-0227). A type that depends on a generic parameter which neither the call's generic
//! arguments nor the types of its arguments settle is not known, and the place keeps no
//! expected type, as before.

use std::collections::BTreeMap;

use crate::ast::{
    Argument, Expr, GenericParam, LanguageEnum, Param, Program, ReturnType, StructDef,
    TopLevelDecl, TypeName,
};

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
/// methods that a `perform` gives a type, by name, and the structs.
pub(super) struct KnownTypes {
    verbs: BTreeMap<String, Signature>,
    methods: BTreeMap<String, Vec<(TypeName, Signature)>>,
    structs: BTreeMap<String, StructDef>,
}

impl KnownTypes {
    pub(super) fn collect(program: &Program) -> Self {
        let mut known =
            Self { verbs: BTreeMap::new(), methods: BTreeMap::new(), structs: BTreeMap::new() };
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
                TopLevelDecl::Struct(structure) => {
                    known.structs.insert(structure.name.clone(), structure.clone());
                }
                _ => {}
            }
        }
        known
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

    /// The parameters of the verb that a call of `callee` calls, by name, with the type each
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
        let signature = self.verbs.get(verb_name(callee, generic_arguments))?;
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
            Expr::Grouping { expression, .. } => self.expression_type(expression, locals),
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

    /// The type of an `if` value or a `case` value: the type of the first arm value that
    /// settles it. An unsuffixed integer literal takes the type of the other arms, so it settles
    /// nothing, and neither does a name or a field read in a `case` arm, whose pattern may bind
    /// the name.
    fn conditional_type(
        &self,
        expression: &Expr,
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        let mut values = Vec::new();
        arm_values(expression, &mut values);
        values.into_iter().find_map(|value| match value {
            Expr::Integer { suffix: None, .. } => None,
            Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Grouping { .. }
                if matches!(expression, Expr::Case { .. }) =>
            {
                None
            }
            value => self.expression_type(value, locals),
        })
    }

    /// The declared type of `field` of the struct `owner`, or of the one a box holds, with the
    /// struct's generic parameters replaced by the arguments of `owner`.
    pub(super) fn field_type(&self, owner: &TypeName, field: &str) -> Option<TypeName> {
        let owner = owner.boxed_contents().unwrap_or(owner);
        let structure = self.structs.get(&owner.name)?;
        let declared = &structure.fields.iter().find(|candidate| candidate.name == field)?.ty;
        let bindings = structure
            .generic_parameters
            .iter()
            .map(|parameter| parameter.name.clone())
            .zip(owner.arguments.iter().cloned())
            .collect::<BTreeMap<_, _>>();
        let generic = structure.generic_parameters.iter().map(|parameter| parameter.name.clone());
        settled(declared, &bindings, &generic.collect::<Vec<_>>())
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
        if let Some(signature) = self.verbs.get(verb_name(callee, generic_arguments)) {
            return self.signature_return(signature, generic_arguments, arguments, locals);
        }
        let methods = self.methods.get(callee)?;
        let receiver = arguments
            .iter()
            .find(|argument| argument.name.as_deref() == Some("self"))
            .or_else(|| arguments.first())
            .and_then(|argument| self.expression_type(&argument.expression, locals))?;
        let (target, signature) =
            methods.iter().find(|(target, _)| target.name == receiver.name)?;
        let returned = self.signature_return(signature, generic_arguments, arguments, locals)?;
        let receiver_type = BTreeMap::from([("Self".to_owned(), target.clone())]);
        Some(substitute(&returned, &receiver_type))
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

/// The values that the arms of the `if` value or `case` value `expression` yield, in order.
fn arm_values<'a>(expression: &'a Expr, values: &mut Vec<&'a Expr>) {
    let tail = |block: &'a crate::ast::Block| match block.statements.last() {
        Some(crate::ast::Stmt::Expression { expression, .. }) => Some(expression),
        _ => None,
    };
    match expression {
        Expr::If { then_branch, else_branch, .. } => {
            values.extend(tail(then_branch));
            match else_branch {
                Some(crate::ast::IfBranch::Block(block)) => values.extend(tail(block)),
                Some(crate::ast::IfBranch::ElseIf(nested)) => arm_values(nested, values),
                None => {}
            }
        }
        Expr::Case { branches, .. } => {
            for branch in branches {
                match &branch.body {
                    crate::ast::CaseBody::Expression(value) => values.push(value),
                    crate::ast::CaseBody::Block(block) => values.extend(tail(block)),
                }
            }
        }
        _ => {}
    }
}
