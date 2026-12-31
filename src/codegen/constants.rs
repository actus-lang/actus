use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Deref;

use crate::ast::{
    BinaryOp, Block, CaseBody, ConstantDecl, EnumPayload, Expr, GenericParam, IfBranch, NodeIds,
    PackStorage, Place, PrimitiveType, Program, Stmt, TopLevelDecl, TypeName, UnaryOp,
    primitive_type,
};
use crate::lexer::SourceSpan;

/// The constants of a program. `integers` has the declared type of each one that is an integer, and
/// `expanding` holds the ones whose values are being inlined, outermost first.
#[derive(Clone)]
struct Inlining {
    values: BTreeMap<String, Expr>,
    integers: BTreeMap<String, String>,
    expanding: RefCell<Vec<String>>,
}

impl Inlining {
    /// The constants that a declaration with the type parameters `parameters` can name: a constant
    /// parameter stands before a constant of its name.
    /// REQ-MOD-0030
    fn inside(&self, parameters: &[GenericParam]) -> Cow<'_, Self> {
        if !parameters.iter().any(|parameter| self.contains_key(&parameter.name)) {
            return Cow::Borrowed(self);
        }
        let mut inside = self.clone();
        inside.values.retain(|name, _| parameters.iter().all(|parameter| parameter.name != *name));
        Cow::Owned(inside)
    }

    /// Whether `length` is the name of an integer constant that is no `Int`. The length of a
    /// `Buffer` is an `Int`, so the name stays and is judged as an owner of its type is (E1021).
    /// REQ-TYPE-0078
    fn is_no_length(&self, length: &Expr) -> bool {
        let Expr::Identifier { name, .. } = length.ungrouped() else { return false };
        self.contains_key(name) && self.integers.get(name).is_some_and(|declared| declared != "Int")
    }
}

impl Deref for Inlining {
    type Target = BTreeMap<String, Expr>;

    fn deref(&self) -> &BTreeMap<String, Expr> {
        &self.values
    }
}

/// Inlines validated constant values before native lowering.
///
/// Constants have no runtime storage or ABI identity. Keeping this rewrite in
/// codegen preparation makes that contract explicit while leaving semantic
/// validation in the semantic phase.
pub(super) fn inline_constants(program: &mut Program) {
    let declared = || {
        program.declarations.iter().filter_map(|declaration| match declaration {
            TopLevelDecl::Constant(constant) => Some(constant),
            _ => None,
        })
    };
    let values = declared().map(|constant| (constant.name.clone(), typed_value(constant)));
    let integers = declared()
        .filter(|constant| is_integer(&constant.ty.name))
        .map(|constant| (constant.name.clone(), constant.ty.name.clone()));
    let constants = Inlining {
        values: values.collect(),
        integers: integers.collect(),
        expanding: RefCell::default(),
    };
    for declaration in &mut program.declarations {
        inline_declaration_types(declaration, &constants);
        match declaration {
            TopLevelDecl::Pack(pack) => {
                for field in &mut pack.fields {
                    if let Some(name) = field.offset_name.as_deref()
                        && let Some(value) =
                            evaluate_constant_name(name, &constants, &mut Vec::new())
                        && let Ok(offset) = u16::try_from(value)
                    {
                        field.offset = offset;
                    }
                }
            }
            TopLevelDecl::Verb(verb) => {
                let inside = constants.inside(&verb.generic_parameters);
                inline_block(&mut verb.body, &inside, &mut verb.node_ids);
            }
            TopLevelDecl::Perform(perform) => {
                for method in &mut perform.methods {
                    inline_block(&mut method.body, &constants, &mut method.node_ids);
                }
            }
            _ => {}
        }
    }
}

/// The value of `constant` as its reader sees it: a literal without a suffix is written with the
/// type that the declaration names, so the place that reads the constant judges the type of the
/// constant and gives the literal none. Any other value has the declared type by its parts.
/// REQ-CG-0062
fn typed_value(constant: &ConstantDecl) -> Expr {
    let mut value = constant.initializer.clone();
    if value.is_plain_numeric_literal()
        && let Some(suffix) = numeric_literal_suffix(&mut value)
    {
        *suffix = Some(constant.ty.name.clone());
    }
    value
}

/// The suffix of the numeric literal under any number of `-` and parentheses.
fn numeric_literal_suffix(literal: &mut Expr) -> Option<&mut Option<String>> {
    match literal {
        Expr::Integer { suffix, .. } | Expr::FloatLiteral { suffix, .. } => Some(suffix),
        Expr::Grouping { expression, .. } | Expr::Unary { expression, .. } => {
            numeric_literal_suffix(expression)
        }
        _ => None,
    }
}

fn is_integer(type_name: &str) -> bool {
    type_name == "Int" || matches!(primitive_type(type_name), Some(PrimitiveType::Integer { .. }))
}

fn inline_declaration_types(declaration: &mut TopLevelDecl, constants: &Inlining) {
    match declaration {
        TopLevelDecl::Struct(definition) => {
            let constants = &*constants.inside(&definition.generic_parameters);
            for field in &mut definition.fields {
                inline_type_name(&mut field.ty, constants);
            }
        }
        TopLevelDecl::Enum(definition) => {
            let constants = &*constants.inside(&definition.generic_parameters);
            for variant in &mut definition.variants {
                match &mut variant.payload {
                    EnumPayload::Tuple(types) => {
                        for type_name in types {
                            inline_type_name(type_name, constants);
                        }
                    }
                    EnumPayload::Struct(fields) => {
                        for field in fields {
                            inline_type_name(&mut field.ty, constants);
                        }
                    }
                    EnumPayload::Unit => {}
                }
            }
        }
        TopLevelDecl::Pack(pack) => inline_pack_storage(&mut pack.storage, constants),
        TopLevelDecl::Verb(verb) => inline_callable_types(verb, constants),
        TopLevelDecl::Perform(perform) => {
            inline_type_name(&mut perform.target, constants);
            for method in &mut perform.methods {
                inline_callable_types(method, constants);
            }
        }
        TopLevelDecl::Role(role) => {
            for method in &mut role.methods {
                inline_params_and_return(&mut method.params, &mut method.return_type, constants);
            }
        }
        TopLevelDecl::ExternalVerb(verb) => {
            let constants = &*constants.inside(&verb.generic_parameters);
            inline_params_and_return(&mut verb.params, &mut verb.return_type, constants);
        }
        TopLevelDecl::Constant(constant) => inline_type_name(&mut constant.ty, constants),
        TopLevelDecl::Serialize(_) | TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_) => {}
    }
}

fn inline_callable_types(verb: &mut crate::ast::VerbDecl, constants: &Inlining) {
    let constants = &*constants.inside(&verb.generic_parameters);
    inline_params_and_return(&mut verb.params, &mut verb.return_type, constants);
    for parameter in &mut verb.generic_parameters {
        if let crate::ast::GenericParamKind::Const { domain } = &mut parameter.kind {
            inline_type_name(domain, constants);
        }
        if let Some(bound) = &mut parameter.bound {
            inline_type_name(bound, constants);
        }
        for bound in &mut parameter.bounds {
            inline_type_name(bound, constants);
        }
    }
}

fn inline_params_and_return(
    params: &mut [crate::ast::Param],
    return_type: &mut Option<crate::ast::ReturnType>,
    constants: &Inlining,
) {
    for parameter in params {
        inline_type_name(&mut parameter.ty, constants);
    }
    if let Some(return_type) = return_type {
        inline_type_name(&mut return_type.ty, constants);
    }
}

fn inline_pack_storage(storage: &mut PackStorage, constants: &Inlining) {
    match storage {
        PackStorage::Scalar(type_name) => inline_type_name(type_name, constants),
        PackStorage::ByteArray { type_name, element, .. } => {
            inline_type_name(type_name, constants);
            inline_type_name(element, constants);
        }
    }
}

fn evaluate_constant_name(
    name: &str,
    constants: &BTreeMap<String, Expr>,
    path: &mut Vec<String>,
) -> Option<i128> {
    if path.iter().any(|entry| entry == name) {
        return None;
    }
    let expression = constants.get(name)?;
    path.push(name.to_owned());
    let value = crate::ast::evaluate_constant_expression(expression, &mut |inner| {
        evaluate_constant_name(inner, constants, path)
    });
    path.pop();
    value
}

fn inline_block(block: &mut Block, constants: &Inlining, ids: &mut NodeIds) {
    for statement in &mut block.statements {
        match statement {
            Stmt::OwnerDecl { initializer, .. } => inline_expression(initializer, constants, ids),
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                inline_place(target, constants, ids);
                inline_expression(value, constants, ids);
            }
            Stmt::Expression { expression, .. } => inline_expression(expression, constants, ids),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                inline_expression(condition, constants, ids);
                inline_block(then_branch, constants, ids);
                if let Some(branch) = else_branch {
                    match branch {
                        IfBranch::Block(block) => inline_block(block, constants, ids),
                        IfBranch::ElseIf(expression) => {
                            inline_expression(expression, constants, ids)
                        }
                    }
                }
            }
            Stmt::Return { value: expression, .. } => inline_expression(expression, constants, ids),
            Stmt::Loop(nested) | Stmt::Block(nested) => inline_block(nested, constants, ids),
            Stmt::ForRange { start, end, body, .. } => {
                inline_expression(start, constants, ids);
                inline_expression(end, constants, ids);
                inline_block(body, constants, ids);
            }
            Stmt::ForArray { collection, body, .. } => {
                inline_expression(collection, constants, ids);
                inline_block(body, constants, ids);
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Drop { .. } => {}
        }
    }
}

fn inline_place(place: &mut Place, constants: &Inlining, ids: &mut NodeIds) {
    match place {
        Place::Binding { .. } => {}
        Place::Field { object, .. } => inline_place(object, constants, ids),
        Place::Index { target, index, .. } => {
            inline_place(target, constants, ids);
            inline_expression(index, constants, ids);
        }
    }
}

/// Replaces each constant name with its value. A name met again inside its own value is a cycle
/// (BUG-0260): it is left as written, so the inlining ends and the analysis of the declarations
/// reports the cycle with E1118 instead of the compiler overflowing its stack.
///
/// REQ-CG-0048: the value that stands in the place of the name is a copy of the value of the
/// constant, made in the verb or the method that reads the constant, so every node of the copy
/// takes a new identity from `ids`, the identities of that verb or method.
fn inline_expression(expression: &mut Expr, constants: &Inlining, ids: &mut NodeIds) {
    if let Expr::Identifier { name, span, .. } = expression
        && !constants.expanding.borrow().contains(name)
        && let Some(replacement) = constants.get(name)
    {
        let use_site = *span;
        constants.expanding.borrow_mut().push(name.clone());
        *expression = replacement.clone();
        expression.renumber(ids);
        inline_expression(expression, constants, ids);
        constants.expanding.borrow_mut().pop();
        relocate_to_use_site(expression, use_site);
        return;
    }
    inline_expression_node(expression, constants, ids);
}

/// Inlines the operand of the unary operation `expression`. `-K` of a constant `K` with an integer
/// type becomes `0 - K`: the sign before a number is a part of the literal, and before a constant
/// it is an action on its value. So the two are judged in one way: a result that the type does not
/// hold is E1138, and `-K` of an unsigned 0 is 0 (REQ-CG-0062).
fn inline_unary(expression: &mut Expr, constants: &Inlining, ids: &mut NodeIds) {
    let Expr::Unary { operator, expression: operand, span, id } = expression else { return };
    let integer = match operand.ungrouped() {
        Expr::Identifier { name, .. } if *operator == UnaryOp::Negate => {
            constants.integers.get(name).filter(|_| constants.contains_key(name)).cloned()
        }
        _ => None,
    };
    inline_expression(operand, constants, ids);
    if integer.is_none() {
        return;
    }
    let zero =
        Expr::Integer { value: "0".to_owned(), suffix: integer, span: *span, id: ids.fresh() };
    let (left, right) = (Box::new(zero), operand.clone());
    *expression = Expr::Binary { left, operator: BinaryOp::Subtract, right, span: *span, id: *id };
}

/// Gives an inlined constant value the span of the name it replaces, so a
/// diagnostic on the value points at the use and not at the declaration. A
/// constant value is built from literals, names, groupings, negations, casts
/// and binary operators only.
fn relocate_to_use_site(expression: &mut Expr, use_site: SourceSpan) {
    match expression {
        Expr::Integer { span, .. }
        | Expr::BoolLiteral { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::Identifier { span, .. } => *span = use_site,
        Expr::Grouping { expression, span, .. }
        | Expr::Unary { expression, span, .. }
        | Expr::Cast { expression, span, .. } => {
            *span = use_site;
            relocate_to_use_site(expression, use_site);
        }
        Expr::Binary { left, right, span, .. } => {
            *span = use_site;
            relocate_to_use_site(left, use_site);
            relocate_to_use_site(right, use_site);
        }
        _ => {}
    }
}

/// REQ-CG-0072: the pass visits every part of the expression.
fn inline_expression_node(expression: &mut Expr, constants: &Inlining, ids: &mut NodeIds) {
    match expression {
        Expr::Grouping { expression, .. } => inline_expression(expression, constants, ids),
        Expr::Unary { .. } => inline_unary(expression, constants, ids),
        Expr::Cast { expression, target, .. } => {
            inline_type_name(target, constants);
            inline_expression(expression, constants, ids);
        }
        Expr::Borrow { expression, .. } | Expr::Try { expression, .. } => {
            inline_expression(expression, constants, ids)
        }
        Expr::Binary { left, right, .. } => {
            inline_expression(left, constants, ids);
            inline_expression(right, constants, ids);
        }
        Expr::Call { callee, resolved_type, arguments, .. } => {
            inline_call(callee, resolved_type.as_mut(), arguments, constants, ids)
        }
        Expr::DottedCall { target, arguments, .. } => {
            inline_dotted_call(target, arguments, constants, ids);
        }
        Expr::Constructor { arguments, .. } => {
            for argument in arguments {
                inline_expression(&mut argument.expression, constants, ids);
            }
        }
        Expr::StructLit { type_arguments, fields, .. } => {
            inline_struct_literal(type_arguments, fields, constants, ids);
        }
        Expr::FieldAccess { object, .. } => {
            inline_expression(object, constants, ids);
        }
        Expr::Index { target: object, index, .. } => {
            inline_expression(object, constants, ids);
            inline_expression(index, constants, ids);
        }
        Expr::Case { subject, branches, .. } => inline_case(subject, branches, constants, ids),
        Expr::If { condition, then_branch, else_branch, .. } => {
            inline_conditional(condition, then_branch, else_branch.as_mut(), constants, ids);
        }
        Expr::BufferLiteral { length, .. } if !constants.is_no_length(length) => {
            inline_expression(length, constants, ids);
        }
        Expr::BufferLiteral { .. }
        | Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. }
        | Expr::Identifier { .. } => {}
    }
}

fn inline_call(
    callee: &mut String,
    resolved_type: Option<&mut TypeName>,
    arguments: &mut [crate::ast::Argument],
    constants: &Inlining,
    ids: &mut NodeIds,
) {
    if let Some(type_name) = resolved_type {
        inline_type_name(type_name, constants);
        if type_name.name == "Array" {
            *callee = type_name.spelling_key();
        }
    }
    for argument in arguments {
        inline_expression(&mut argument.expression, constants, ids);
    }
}

/// The constants are inlined before the analysis has rejected a dotted call,
/// so its target and arguments are inlined as sub-expressions.
fn inline_dotted_call(
    target: &mut Expr,
    arguments: &mut [crate::ast::Argument],
    constants: &Inlining,
    ids: &mut NodeIds,
) {
    inline_expression(target, constants, ids);
    for argument in arguments {
        inline_expression(&mut argument.expression, constants, ids);
    }
}

fn inline_struct_literal(
    type_arguments: &mut [TypeName],
    fields: &mut [crate::ast::StructFieldInit],
    constants: &Inlining,
    ids: &mut NodeIds,
) {
    for type_argument in type_arguments {
        inline_type_name(type_argument, constants);
    }
    for field in fields {
        inline_expression(&mut field.value, constants, ids);
    }
}

fn inline_case(
    subject: &mut Box<Expr>,
    branches: &mut [crate::ast::CaseBranch],
    constants: &Inlining,
    ids: &mut NodeIds,
) {
    inline_expression(subject, constants, ids);
    for branch in branches {
        if let Some(guard) = &mut branch.guard {
            inline_expression(guard, constants, ids);
        }
        match &mut branch.body {
            CaseBody::Expression(value) => inline_expression(value, constants, ids),
            CaseBody::Block(block) => inline_block(block, constants, ids),
        }
    }
}

/// REQ-MOD-0010: array capacities are evaluated under the constant name as written.
fn inline_type_name(type_name: &mut TypeName, constants: &Inlining) {
    for argument in &mut type_name.arguments {
        inline_type_name(argument, constants);
    }
    if type_name.name != "Array" || type_name.arguments.len() != 2 {
        return;
    }
    let capacity = &mut type_name.arguments[1];
    if let Some(value) = evaluate_constant_name(&capacity.name, constants, &mut Vec::new()) {
        capacity.name = value.to_string();
    }
}

fn inline_conditional(
    condition: &mut Expr,
    then_branch: &mut Block,
    else_branch: Option<&mut IfBranch>,
    constants: &Inlining,
    ids: &mut NodeIds,
) {
    inline_expression(condition, constants, ids);
    inline_block(then_branch, constants, ids);
    if let Some(branch) = else_branch {
        match branch {
            IfBranch::Block(block) => inline_block(block, constants, ids),
            IfBranch::ElseIf(expression) => inline_expression(expression, constants, ids),
        }
    }
}
