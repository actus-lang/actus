use crate::ast::{
    Block, Expr, ForBinding, NamedPattern, Param, Pattern, ReturnType, Stmt, VariantPayload,
};
use crate::semantic::TypeSubstitution;

use super::type_names::canonical_type_name;
use super::verbs::specialized_name;

pub(super) fn specialize_param(param: &Param, substitution: &TypeSubstitution) -> Param {
    Param { ty: substitution.apply(&param.ty), ..param.clone() }
}

pub(super) fn specialize_return_type(
    return_type: &ReturnType,
    substitution: &TypeSubstitution,
) -> ReturnType {
    ReturnType { ty: substitution.apply(&return_type.ty), ..return_type.clone() }
}

/// The body of an instance. REQ-CG-0048: the instance is a new owner whose nodes are those of
/// the generic body with the types of the instance, so each keeps the identity it has there.
pub(super) fn specialize_block(block: &Block, substitution: &TypeSubstitution) -> Block {
    Block {
        statements: block
            .statements
            .iter()
            .map(|statement| specialize_statement(statement, substitution))
            .collect(),
        span: block.span,
        id: block.id,
    }
}

fn specialize_statement(statement: &Stmt, substitution: &TypeSubstitution) -> Stmt {
    match statement {
        Stmt::OwnerDecl { .. } => specialize_owner_declaration(statement, substitution),
        Stmt::Assignment { target, value, span, id, .. } => Stmt::Assignment {
            target: specialize_place(target, substitution),
            value: specialize_expression(value, substitution),
            span: *span,
            id: *id,
        },
        Stmt::CompoundAssignment { target, operator, value, span, id, .. } => {
            Stmt::CompoundAssignment {
                target: specialize_place(target, substitution),
                operator: *operator,
                value: specialize_expression(value, substitution),
                span: *span,
                id: *id,
            }
        }
        Stmt::Expression { expression, span, id, .. } => Stmt::Expression {
            expression: specialize_expression(expression, substitution),
            span: *span,
            id: *id,
        },
        Stmt::If { condition, then_branch, else_branch, span, id, .. } => Stmt::If {
            condition: specialize_expression(condition, substitution),
            then_branch: specialize_block(then_branch, substitution),
            else_branch: else_branch
                .as_ref()
                .map(|branch| specialize_if_branch(branch, substitution)),
            span: *span,
            id: *id,
        },
        Stmt::Return { value, span, id } => {
            Stmt::Return { value: specialize_expression(value, substitution), span: *span, id: *id }
        }
        Stmt::Loop(block) => Stmt::Loop(specialize_block(block, substitution)),
        Stmt::ForRange { .. } | Stmt::ForArray { .. } => specialize_loop(statement, substitution),
        Stmt::Block(block) => Stmt::Block(specialize_block(block, substitution)),
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Drop { .. } => statement.clone(),
    }
}

/// A `for` statement of the body of an instance.
fn specialize_loop(statement: &Stmt, substitution: &TypeSubstitution) -> Stmt {
    match statement {
        Stmt::ForRange { binding, start, end, body, span, id, .. } => Stmt::ForRange {
            binding: specialize_for_binding(binding, substitution),
            start: specialize_expression(start, substitution),
            end: Box::new(specialize_expression(end, substitution)),
            body: specialize_block(body, substitution),
            span: *span,
            id: *id,
        },
        Stmt::ForArray { binding, collection, body, span, id, .. } => Stmt::ForArray {
            binding: specialize_for_binding(binding, substitution),
            collection: specialize_expression(collection, substitution),
            body: specialize_block(body, substitution),
            span: *span,
            id: *id,
        },
        _ => statement.clone(),
    }
}

fn specialize_for_binding(binding: &ForBinding, substitution: &TypeSubstitution) -> ForBinding {
    ForBinding {
        ty: binding.ty.as_ref().map(|name| specialize_type_annotation(name, substitution)),
        written_type: binding.written_type.as_ref().map(|written| substitution.apply(written)),
        ..binding.clone()
    }
}

fn specialize_place(
    target: &crate::ast::Place,
    substitution: &TypeSubstitution,
) -> crate::ast::Place {
    match target {
        crate::ast::Place::Binding { name, span, id, .. } => {
            crate::ast::Place::Binding { name: name.clone(), span: *span, id: *id }
        }
        crate::ast::Place::Field { object, field, span, id, .. } => crate::ast::Place::Field {
            object: Box::new(specialize_place(object, substitution)),
            field: field.clone(),
            span: *span,
            id: *id,
        },
        crate::ast::Place::Index { target, index, span, id, .. } => crate::ast::Place::Index {
            target: Box::new(specialize_place(target, substitution)),
            index: Box::new(specialize_expression(index, substitution)),
            span: *span,
            id: *id,
        },
    }
}

/// REQ-CG-0048, REQ-TYPE-0047: the declaration keeps its identity and has the type of the instance.
fn specialize_owner_declaration(statement: &Stmt, substitution: &TypeSubstitution) -> Stmt {
    let Stmt::OwnerDecl { origin, role, name, ty, resolved_type, span, initializer, id } =
        statement
    else {
        unreachable!()
    };
    let resolved_type = resolved_type.as_ref().map(|type_name| substitution.apply(type_name));
    // The owner of an instance is written with the type of the
    // instance, so no later phase reads the name of a type parameter as a type of that name.
    let ty = ty.as_ref().map(|written| match &resolved_type {
        Some(resolved) => canonical_type_name(resolved),
        None => specialize_type_annotation(written, substitution),
    });
    Stmt::OwnerDecl {
        origin: *origin,
        role: role.clone(),
        name: name.clone(),
        ty,
        resolved_type,
        initializer: specialize_expression(initializer, substitution),
        span: *span,
        id: *id,
    }
}

fn specialize_type_annotation(type_name: &str, substitution: &TypeSubstitution) -> String {
    let Some((name, arguments)) = type_name.split_once('[') else {
        return substitution
            .apply_const(type_name)
            .map_or_else(|| type_name.to_owned(), str::to_owned);
    };
    let arguments = arguments.strip_suffix(']').unwrap_or(arguments);
    format!(
        "{name}[{}]",
        split_type_arguments(arguments)
            .into_iter()
            .map(|argument| argument.trim().to_owned())
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn specialize_if_branch(
    branch: &crate::ast::IfBranch,
    substitution: &TypeSubstitution,
) -> crate::ast::IfBranch {
    match branch {
        crate::ast::IfBranch::Block(block) => {
            crate::ast::IfBranch::Block(specialize_block(block, substitution))
        }
        crate::ast::IfBranch::ElseIf(expression) => {
            crate::ast::IfBranch::ElseIf(Box::new(specialize_expression(expression, substitution)))
        }
    }
}

fn specialize_expression(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    match expression {
        Expr::Identifier { name, span, id, .. } => {
            substitution.const_value(name, *span, *id).unwrap_or_else(|| expression.clone())
        }
        Expr::Grouping { expression: child, span, id, .. } => Expr::Grouping {
            expression: Box::new(specialize_expression(child, substitution)),
            span: *span,
            id: *id,
        },
        Expr::Borrow { expression: child, span, id, .. } => Expr::Borrow {
            expression: Box::new(specialize_expression(child, substitution)),
            span: *span,
            id: *id,
        },
        Expr::Try { expression: child, span, id, .. } => Expr::Try {
            expression: Box::new(specialize_expression(child, substitution)),
            span: *span,
            id: *id,
        },
        Expr::Unary { operator, expression: child, span, id, .. } => Expr::Unary {
            operator: *operator,
            expression: Box::new(specialize_expression(child, substitution)),
            span: *span,
            id: *id,
        },
        Expr::Cast { expression: child, target, span, id, .. } => Expr::Cast {
            expression: Box::new(specialize_expression(child, substitution)),
            target: substitution.apply(target),
            span: *span,
            id: *id,
        },
        Expr::BufferLiteral { length, span, id, .. } => Expr::BufferLiteral {
            length: Box::new(specialize_expression(length, substitution)),
            span: *span,
            id: *id,
        },
        Expr::Binary { .. } => specialize_binary(expression, substitution),
        Expr::Call { .. } => specialize_call(expression, substitution),
        Expr::Constructor { .. } => specialize_constructor(expression, substitution),
        Expr::StructLit { .. } => specialize_struct_literal(expression, substitution),
        Expr::FieldAccess { .. } => specialize_field_access(expression, substitution),
        Expr::Index { .. } => specialize_index(expression, substitution),
        Expr::If { .. } => specialize_if(expression, substitution),
        Expr::Case { .. } => specialize_case(expression, substitution),
        Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => expression.clone(),
        Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
    }
}

fn specialize_index(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    let Expr::Index { target, index, span, id, .. } = expression else { unreachable!() };
    Expr::Index {
        target: Box::new(specialize_expression(target, substitution)),
        index: Box::new(specialize_expression(index, substitution)),
        span: *span,
        id: *id,
    }
}

fn specialize_if(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    let Expr::If { condition, then_branch, else_branch, span, id, .. } = expression else {
        unreachable!()
    };
    Expr::If {
        condition: Box::new(specialize_expression(condition, substitution)),
        then_branch: specialize_block(then_branch, substitution),
        else_branch: else_branch.as_ref().map(|branch| specialize_if_branch(branch, substitution)),
        span: *span,
        id: *id,
    }
}

fn specialize_binary(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    let Expr::Binary { left, operator, right, span, id, .. } = expression else { unreachable!() };
    Expr::Binary {
        left: Box::new(specialize_expression(left, substitution)),
        operator: *operator,
        right: Box::new(specialize_expression(right, substitution)),
        span: *span,
        id: *id,
    }
}

fn specialize_call(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    let Expr::Call { callee, generic_arguments, arguments, resolved_type, span, id, .. } =
        expression
    else {
        unreachable!()
    };
    let generic_arguments =
        generic_arguments.iter().map(|argument| substitution.apply(argument)).collect::<Vec<_>>();
    if callee.starts_with("size_of[") || callee.starts_with("align_of[") {
        let specialized = specialize_size_of_callee(callee, &generic_arguments, substitution);
        return Expr::Call {
            callee: specialized,
            resolved_type: resolved_type.as_ref().map(|type_name| substitution.apply(type_name)),
            generic_arguments,
            arguments: Vec::new(),
            span: *span,
            id: *id,
        };
    }
    if callee == "copy" && arguments.len() == 1 && arguments[0].name.as_deref() == Some("value") {
        return Expr::Call {
            callee: "copy".to_owned(),
            resolved_type: resolved_type.as_ref().map(|type_name| substitution.apply(type_name)),
            generic_arguments,
            arguments: specialize_arguments(arguments, substitution),
            span: *span,
            id: *id,
        };
    }
    // The instance that the call reaches at this place. A call that writes its type
    // arguments spells the instance.
    let callee = match substitution.apply_call(callee, *span) {
        Some(bound) => bound.to_owned(),
        None if callee.contains('[') => {
            let constructs = resolved_type.is_some();
            specialize_callee_name((callee, constructs), &generic_arguments, substitution)
        }
        None => callee.clone(),
    };
    Expr::Call {
        callee,
        resolved_type: resolved_type.as_ref().map(|type_name| substitution.apply(type_name)),
        generic_arguments: Vec::new(),
        arguments: specialize_arguments(arguments, substitution),
        span: *span,
        id: *id,
    }
}

fn specialize_size_of_callee(
    callee: &str,
    generic_arguments: &[crate::ast::TypeName],
    substitution: &TypeSubstitution,
) -> String {
    let Some((name, _)) = callee.split_once('[') else { return callee.to_owned() };
    let arguments = generic_arguments
        .iter()
        .map(|argument| canonical_type_name(&substitution.apply(argument)))
        .collect::<Vec<_>>();
    format!("{name}[{}]", arguments.join(","))
}

/// The name of a call that writes type arguments, in an instance: of the instance of the verb that
/// it names, or of the type that it constructs, which the annotation of the call resolved.
/// REQ-MOD-0031
fn specialize_callee_name(
    (callee, constructs): (&str, bool),
    generic_arguments: &[crate::ast::TypeName],
    substitution: &TypeSubstitution,
) -> String {
    let Some((name, _)) = callee.split_once('[') else { return callee.to_owned() };
    if generic_arguments.is_empty() {
        return callee.to_owned();
    }
    let arguments =
        generic_arguments.iter().map(|argument| substitution.apply(argument)).collect::<Vec<_>>();
    if !constructs {
        return specialized_name(name, &arguments);
    }
    let arguments = arguments.iter().map(canonical_type_name).collect::<Vec<_>>();
    format!("{name}[{}]", arguments.join(","))
}

fn split_type_arguments(arguments: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut depth = 0;
    for (index, character) in arguments.char_indices() {
        match character {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                result.push(&arguments[start..index]);
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    result.push(&arguments[start..]);
    result
}

/// REQ-CG-0057: each argument of a constructor of an instance names the payload slot that it
/// stands for in the verb as it is written, so the instance is paired as its verb is, whatever
/// it gives the type parameters.
fn specialize_constructor(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    let Expr::Constructor { enum_type, variant, arguments, parentheses, span, id } = expression
    else {
        unreachable!()
    };
    let mut arguments = specialize_arguments(arguments, substitution);
    let slots = substitution.written_slots(*id).filter(|slots| slots.len() == arguments.len());
    for (argument, slot) in arguments.iter_mut().zip(slots.into_iter().flatten()) {
        argument.name = Some(slot.clone());
    }
    Expr::Constructor {
        enum_type: substitution.apply(enum_type),
        variant: variant.clone(),
        arguments,
        parentheses: *parentheses,
        span: *span,
        id: *id,
    }
}

fn specialize_struct_literal(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    let Expr::StructLit { name, type_arguments, resolved_type, fields, span, id, .. } = expression
    else {
        unreachable!()
    };
    Expr::StructLit {
        name: name.clone(),
        type_arguments: type_arguments.iter().map(|ty| substitution.apply(ty)).collect(),
        resolved_type: resolved_type.as_ref().map(|type_name| substitution.apply(type_name)),
        fields: fields
            .iter()
            .map(|field| crate::ast::StructFieldInit {
                value: specialize_expression(&field.value, substitution),
                ..field.clone()
            })
            .collect(),
        span: *span,
        id: *id,
    }
}

fn specialize_field_access(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    let Expr::FieldAccess { object, field, resolved_type, span, id, .. } = expression else {
        unreachable!()
    };
    Expr::FieldAccess {
        object: Box::new(specialize_expression(object, substitution)),
        field: field.clone(),
        resolved_type: resolved_type.as_ref().map(|type_name| substitution.apply(type_name)),
        span: *span,
        id: *id,
    }
}

fn specialize_case(expression: &Expr, substitution: &TypeSubstitution) -> Expr {
    let Expr::Case { mode, subject, branches, span, id, .. } = expression else { unreachable!() };
    Expr::Case {
        mode: *mode,
        subject: Box::new(specialize_expression(subject, substitution)),
        branches: branches
            .iter()
            .map(|branch| crate::ast::CaseBranch {
                guard: branch
                    .guard
                    .as_ref()
                    .map(|guard| Box::new(specialize_expression(guard, substitution))),
                body: specialize_case_body(&branch.body, substitution),
                pattern: specialize_pattern(&branch.pattern, substitution),
                ..branch.clone()
            })
            .collect(),
        span: *span,
        id: *id,
    }
}

/// REQ-CG-0057: each sub-pattern of a pattern of an instance names the payload slot that it
/// stands for in the verb as it is written: a sub-pattern without a name gets the name of its
/// slot, which for a positional slot is its place.
fn specialize_pattern(pattern: &Pattern, substitution: &TypeSubstitution) -> Pattern {
    let Pattern::Variant { payload: VariantPayload::Positional(bindings), id, .. } = pattern else {
        return pattern.clone();
    };
    let slots = substitution.written_slots(*id).filter(|slots| slots.len() == bindings.len());
    let Some(slots) = slots else { return pattern.clone() };
    let name = |(binding, slot): (&crate::ast::PatternBinding, &String)| NamedPattern {
        name: slot.clone(),
        binding: binding.clone(),
        span: binding.span,
    };
    let mut specialized = pattern.clone();
    if let Pattern::Variant { payload, .. } = &mut specialized {
        *payload = VariantPayload::Named(bindings.iter().zip(slots).map(name).collect());
    }
    specialized
}

fn specialize_case_body(
    body: &crate::ast::CaseBody,
    substitution: &TypeSubstitution,
) -> crate::ast::CaseBody {
    match body {
        crate::ast::CaseBody::Expression(value) => {
            crate::ast::CaseBody::Expression(Box::new(specialize_expression(value, substitution)))
        }
        crate::ast::CaseBody::Block(block) => {
            crate::ast::CaseBody::Block(specialize_block(block, substitution))
        }
    }
}

fn specialize_arguments(
    arguments: &[crate::ast::Argument],
    substitution: &TypeSubstitution,
) -> Vec<crate::ast::Argument> {
    arguments
        .iter()
        .map(|argument| crate::ast::Argument {
            expression: specialize_expression(&argument.expression, substitution),
            ..argument.clone()
        })
        .collect()
}
