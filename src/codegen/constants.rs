use std::collections::{HashMap, HashSet};
use std::ops::Deref;

use crate::ast::{
    BinaryOp, Block, CaseBody, EnumPayload, Expr, IfBranch, PackStorage, Place, Program, Stmt,
    TopLevelDecl, TypeName, UnaryOp,
};
use crate::lexer::SourceSpan;

/// The constants of a program and the names of its types. A name that is a declared type is a
/// spelling (`left::Header`) and keeps its qualifier; any other qualifier is dropped from a type
/// name.
struct Inlining {
    values: HashMap<String, Expr>,
    declared: HashSet<String>,
}

impl Deref for Inlining {
    type Target = HashMap<String, Expr>;

    fn deref(&self) -> &HashMap<String, Expr> {
        &self.values
    }
}

/// Inlines validated constant values before native lowering.
///
/// Constants have no runtime storage or ABI identity. Keeping this rewrite in
/// codegen preparation makes that contract explicit while leaving semantic
/// validation in the semantic phase.
pub(super) fn inline_constants(program: &mut Program) {
    let constants = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Constant(constant) => {
                Some((constant.name.clone(), constant.initializer.clone()))
            }
            _ => None,
        })
        .collect::<HashMap<_, _>>();
    let declared = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Struct(definition) => Some(definition.name.clone()),
            TopLevelDecl::Enum(definition) => Some(definition.name.clone()),
            TopLevelDecl::Pack(definition) => Some(definition.name.clone()),
            TopLevelDecl::Role(definition) => Some(definition.name.clone()),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let constants = Inlining { values: constants, declared };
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
            TopLevelDecl::Verb(verb) => inline_block(&mut verb.body, &constants),
            TopLevelDecl::Perform(perform) => {
                for method in &mut perform.methods {
                    inline_block(&mut method.body, &constants);
                }
            }
            _ => {}
        }
    }
}

fn inline_declaration_types(declaration: &mut TopLevelDecl, constants: &Inlining) {
    match declaration {
        TopLevelDecl::Struct(definition) => {
            for field in &mut definition.fields {
                inline_type_name(&mut field.ty, constants);
            }
        }
        TopLevelDecl::Enum(definition) => {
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
            inline_params_and_return(&mut verb.params, &mut verb.return_type, constants);
        }
        TopLevelDecl::Constant(constant) => inline_type_name(&mut constant.ty, constants),
        TopLevelDecl::Serialize(_) | TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_) => {}
    }
}

fn inline_callable_types(verb: &mut crate::ast::VerbDecl, constants: &Inlining) {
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
    constants: &HashMap<String, Expr>,
    path: &mut Vec<String>,
) -> Option<i128> {
    if path.iter().any(|entry| entry == name) {
        return None;
    }
    let expression = constants.get(name)?;
    path.push(name.to_owned());
    let value = evaluate_constant_expression(expression, constants, path);
    path.pop();
    value
}

fn evaluate_constant_expression(
    expression: &Expr,
    constants: &HashMap<String, Expr>,
    path: &mut Vec<String>,
) -> Option<i128> {
    match expression {
        Expr::Integer { value, .. } => value.parse().ok(),
        Expr::Identifier { name, .. } => evaluate_constant_name(name, constants, path),
        Expr::Grouping { expression, .. } => {
            evaluate_constant_expression(expression, constants, path)
        }
        Expr::Cast { expression, .. } => evaluate_constant_expression(expression, constants, path),
        Expr::Unary { operator, expression, .. } => {
            let value = evaluate_constant_expression(expression, constants, path)?;
            match operator {
                UnaryOp::Negate => value.checked_neg(),
                UnaryOp::BitwiseNot => Some(!value),
                UnaryOp::WrappingNegate | UnaryOp::LogicalNot => None,
            }
        }
        Expr::Binary { left, operator, right, .. } => {
            let left = evaluate_constant_expression(left, constants, path)?;
            let right = evaluate_constant_expression(right, constants, path)?;
            match operator {
                BinaryOp::Add => left.checked_add(right),
                BinaryOp::Subtract => left.checked_sub(right),
                BinaryOp::Multiply => left.checked_mul(right),
                BinaryOp::Divide => left.checked_div(right),
                BinaryOp::Remainder => left.checked_rem(right),
                BinaryOp::BitwiseAnd => Some(left & right),
                BinaryOp::BitwiseOr => Some(left | right),
                BinaryOp::BitwiseXor => Some(left ^ right),
                BinaryOp::ShiftLeft => left.checked_shl(u32::try_from(right).ok()?),
                BinaryOp::ShiftRight => left.checked_shr(u32::try_from(right).ok()?),
                _ => None,
            }
        }
        _ => None,
    }
}

fn inline_block(block: &mut Block, constants: &Inlining) {
    for statement in &mut block.statements {
        match statement {
            Stmt::OwnerDecl { initializer, .. } => inline_expression(initializer, constants),
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                inline_place(target, constants);
                inline_expression(value, constants);
            }
            Stmt::Expression { expression, .. } => inline_expression(expression, constants),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                inline_expression(condition, constants);
                inline_block(then_branch, constants);
                if let Some(branch) = else_branch {
                    match branch {
                        IfBranch::Block(block) => inline_block(block, constants),
                        IfBranch::ElseIf(expression) => inline_expression(expression, constants),
                    }
                }
            }
            Stmt::Return { value: Some(expression), .. } => {
                inline_expression(expression, constants)
            }
            Stmt::Loop(nested) | Stmt::Block(nested) => inline_block(nested, constants),
            Stmt::ForRange { start, end, body, .. } => {
                inline_expression(start, constants);
                inline_expression(end, constants);
                inline_block(body, constants);
            }
            Stmt::ForArray { collection, body, .. } => {
                inline_expression(collection, constants);
                inline_block(body, constants);
            }
            Stmt::Return { value: None, .. }
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Drop { .. } => {}
        }
    }
}

fn inline_place(place: &mut Place, constants: &Inlining) {
    match place {
        Place::Binding { .. } => {}
        Place::Field { object, .. } => inline_place(object, constants),
        Place::Index { target, index, .. } => {
            inline_place(target, constants);
            inline_expression(index, constants);
        }
    }
}

fn inline_expression(expression: &mut Expr, constants: &Inlining) {
    if let Expr::Identifier { name, span } = expression
        && let Some(replacement) = constants.get(name)
    {
        let use_site = *span;
        *expression = replacement.clone();
        inline_expression(expression, constants);
        relocate_to_use_site(expression, use_site);
        return;
    }
    inline_expression_node(expression, constants);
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
        Expr::Grouping { expression, span }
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

fn inline_expression_node(expression: &mut Expr, constants: &Inlining) {
    match expression {
        Expr::Grouping { expression, .. } | Expr::Unary { expression, .. } => {
            inline_expression(expression, constants)
        }
        Expr::Cast { expression, target, .. } => {
            inline_type_name(target, constants);
            inline_expression(expression, constants);
        }
        Expr::Borrow { expression, .. } | Expr::Try { expression, .. } => {
            inline_expression(expression, constants)
        }
        Expr::Binary { left, right, .. } => {
            inline_expression(left, constants);
            inline_expression(right, constants);
        }
        Expr::Call { callee, resolved_type, arguments, .. } => {
            inline_call(callee, resolved_type.as_mut(), arguments, constants)
        }
        Expr::DottedCall { target, arguments, .. } => {
            inline_dotted_call(target, arguments, constants);
        }
        Expr::Constructor { arguments, .. } => {
            for argument in arguments {
                inline_expression(&mut argument.expression, constants);
            }
        }
        Expr::StructLit { name, type_arguments, fields, .. } => {
            inline_struct_literal(name, type_arguments, fields, constants);
        }
        Expr::FieldAccess { object, .. } => {
            if let Expr::Identifier { name, .. } = object.as_mut()
                && name.find('[').is_none_or(|open| name[..open].contains("::"))
                && !constants.declared.contains(name.split('[').next().unwrap_or(name))
                && let Some((_, member)) = name.split_once("::")
            {
                *name = member.to_owned();
            }
            inline_expression(object, constants);
        }
        Expr::Index { target: object, index, .. } => {
            inline_expression(object, constants);
            inline_expression(index, constants);
        }
        Expr::Case { subject, branches, .. } => inline_case(subject, branches, constants),
        Expr::If { condition, then_branch, else_branch, .. } => {
            inline_conditional(condition, then_branch, else_branch.as_mut(), constants);
        }
        Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::BufferLiteral { .. }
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
) {
    if let Some(type_name) = resolved_type {
        inline_type_name(type_name, constants);
        if type_name.name == "Array" {
            *callee = type_name.spelling_key();
        }
    }
    for argument in arguments {
        inline_expression(&mut argument.expression, constants);
    }
}

/// The constants are inlined before the analysis has rejected a dotted call,
/// so its target and arguments are inlined as sub-expressions.
fn inline_dotted_call(
    target: &mut Expr,
    arguments: &mut [crate::ast::Argument],
    constants: &Inlining,
) {
    inline_expression(target, constants);
    for argument in arguments {
        inline_expression(&mut argument.expression, constants);
    }
}

fn inline_struct_literal(
    name: &mut String,
    type_arguments: &mut [TypeName],
    fields: &mut [crate::ast::StructFieldInit],
    constants: &Inlining,
) {
    if !constants.declared.contains(name.as_str())
        && let Some((_, member)) = name.split_once("::")
    {
        *name = member.to_owned();
    }
    for type_argument in type_arguments {
        inline_type_name(type_argument, constants);
    }
    for field in fields {
        inline_expression(&mut field.value, constants);
    }
}

fn inline_case(
    subject: &mut Box<Expr>,
    branches: &mut [crate::ast::CaseBranch],
    constants: &Inlining,
) {
    inline_expression(subject, constants);
    for branch in branches {
        if let Some(guard) = &mut branch.guard {
            inline_expression(guard, constants);
        }
        match &mut branch.body {
            CaseBody::Expression(value) => inline_expression(value, constants),
            CaseBody::Block(block) => inline_block(block, constants),
        }
    }
}

/// REQ-MOD-0010: array capacities are evaluated under the constant name as written.
fn inline_type_name(type_name: &mut TypeName, constants: &Inlining) {
    // The capacity is a constant of the module its importer names, so it is
    // evaluated under the name as written, before a qualifier is dropped from
    // the type names.
    let written_capacity = (type_name.name == "Array" && type_name.arguments.len() == 2)
        .then(|| evaluate_constant_name(&type_name.arguments[1].name, constants, &mut Vec::new()))
        .flatten();
    if !constants.declared.contains(type_name.name.as_str())
        && let Some((_, member)) = type_name.name.split_once("::")
    {
        type_name.name = member.to_owned();
    }
    for argument in &mut type_name.arguments {
        inline_type_name(argument, constants);
    }
    if type_name.name != "Array" || type_name.arguments.len() != 2 {
        return;
    }
    let capacity = &mut type_name.arguments[1];
    if let Some(value) = written_capacity
        .or_else(|| evaluate_constant_name(&capacity.name, constants, &mut Vec::new()))
    {
        capacity.name = value.to_string();
    }
}

fn inline_conditional(
    condition: &mut Expr,
    then_branch: &mut Block,
    else_branch: Option<&mut IfBranch>,
    constants: &Inlining,
) {
    inline_expression(condition, constants);
    inline_block(then_branch, constants);
    if let Some(branch) = else_branch {
        match branch {
            IfBranch::Block(block) => inline_block(block, constants),
            IfBranch::ElseIf(expression) => inline_expression(expression, constants),
        }
    }
}
