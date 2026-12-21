use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Argument, BindingOrigin, Block, Expr, IfBranch, NodeId, NodeIds, Param, Role, Stmt,
    TopLevelDecl, TypeName,
};
use crate::parser::expression_span;

use super::declared_parts::DeclaredParts;
use super::evaluation_steps::Steps;

#[derive(Clone)]
struct ParameterSpec {
    name: String,
    role: Role,
    ty: String,
}

type SignatureMap = BTreeMap<String, Vec<ParameterSpec>>;

pub(super) struct NormalizationContext<'a> {
    signatures: &'a SignatureMap,
    constants: &'a BTreeSet<String>,
    pub(super) declared: &'a DeclaredParts,
    counter: usize,
    used_names: BTreeSet<String>,
    /// The generated locals declared so far.
    generated: BTreeSet<String>,
    /// REQ-CG-0048: the identities of the verb or the method being normalized, which the
    /// statements and the expressions that the normalization adds to it take theirs from.
    pub(super) node_ids: NodeIds,
}

impl NormalizationContext<'_> {
    /// A name for a new generated local, which no source name and no earlier
    /// generated local uses.
    pub(super) fn generated_name(&mut self) -> String {
        loop {
            let candidate = format!("__actus_generated_{}", self.counter);
            self.counter += 1;
            if self.used_names.insert(candidate.clone()) {
                self.generated.insert(candidate.clone());
                return candidate;
            }
        }
    }

    /// REQ-CG-0048: the identity of a node that the normalization adds to the verb or the
    /// method being normalized.
    pub(super) fn node_id(&mut self) -> NodeId {
        self.node_ids.fresh()
    }

    /// Whether `expression` is the read of a constant.
    pub(super) fn names_constant(&self, expression: &Expr) -> bool {
        matches!(expression, Expr::Identifier { name, .. } if self.constants.contains(name))
    }

    /// Whether `expression` is the read of a generated local.
    pub(super) fn names_generated_local(&self, expression: &Expr) -> bool {
        matches!(expression, Expr::Identifier { name, .. } if self.generated.contains(name))
    }

    /// Records the local that `statement` declares when an earlier
    /// normalization generated it.
    fn record_generated_local(&mut self, statement: &Stmt) {
        if let Stmt::OwnerDecl { origin: BindingOrigin::Analysis, name, .. } = statement {
            self.generated.insert(name.clone());
        }
    }
}

pub(crate) fn normalize_program(program: &crate::ast::Program) -> crate::ast::Program {
    let signatures = signatures(program);
    let constants = constant_names(program);
    let declared = DeclaredParts::of(program);
    let mut normalized = program.clone();
    super::parentheses::remove_parentheses(&mut normalized);
    super::conditional_reads::distribute_reads(&mut normalized);
    normalized.rewrite(&mut super::conditional_reads::ObservedParts { declared: &declared });
    let mut context = NormalizationContext {
        signatures: &signatures,
        constants: &constants,
        declared: &declared,
        counter: 0,
        used_names: source_names(program),
        generated: BTreeSet::new(),
        node_ids: NodeIds::default(),
    };
    for declaration in &mut normalized.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => normalize_verb(verb, &mut context),
            TopLevelDecl::Perform(perform) => {
                for method in &mut perform.methods {
                    normalize_verb(method, &mut context);
                }
            }
            _ => {}
        }
    }
    normalized
}

/// REQ-CG-0048: normalizes the body of `verb` with the identities of `verb`, so that every node
/// the normalization adds to the body is a node of `verb`.
fn normalize_verb(verb: &mut crate::ast::VerbDecl, context: &mut NormalizationContext<'_>) {
    context.node_ids = std::mem::take(&mut verb.node_ids);
    normalize_block(&mut verb.body, context);
    verb.node_ids = std::mem::take(&mut context.node_ids);
}

/// REQ-OWN-0066: every name the program writes, so that no generated local takes one of them
/// and source code can never name a generated local.
fn source_names(program: &crate::ast::Program) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for declaration in &program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => {
                names.insert(verb.name.clone());
                names.extend(verb.params.iter().map(|param| param.name.clone()));
                super::written_names::collect_written_names(&verb.body, &mut names);
            }
            TopLevelDecl::Perform(perform) => {
                for method in &perform.methods {
                    names.insert(method.name.clone());
                    names.extend(method.params.iter().map(|param| param.name.clone()));
                    super::written_names::collect_written_names(&method.body, &mut names);
                }
            }
            _ => {}
        }
    }
    names
}

fn signatures(program: &crate::ast::Program) -> SignatureMap {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) => Some((verb.name.clone(), parameter_specs(&verb.params))),
            _ => None,
        })
        .collect()
}

fn constant_names(program: &crate::ast::Program) -> BTreeSet<String> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Constant(constant) => Some(constant.name.clone()),
            _ => None,
        })
        .collect()
}

fn parameter_specs(params: &[Param]) -> Vec<ParameterSpec> {
    params
        .iter()
        .map(|param| ParameterSpec {
            name: param.name.clone(),
            role: param.role.clone(),
            ty: type_name(&param.ty),
        })
        .collect()
}

fn normalize_block(block: &mut Block, context: &mut NormalizationContext<'_>) {
    let statements = std::mem::take(&mut block.statements);
    let mut normalized = Vec::with_capacity(statements.len());
    for mut statement in statements {
        context.record_generated_local(&statement);
        let mut generated = Vec::new();
        normalize_statement(&mut statement, context, &mut generated);
        // The arms of a conditional value are blocks of their own (bug #130).
        for owner in generated.iter_mut().chain(std::iter::once(&mut statement)) {
            for block in super::conditional_tries::value_blocks(owner, context) {
                normalize_block(block, context);
            }
        }
        normalized.extend(generated);
        normalized.push(statement);
    }
    block.statements = normalized;
}

fn normalize_statement(
    statement: &mut Stmt,
    context: &mut NormalizationContext<'_>,
    generated: &mut Vec<Stmt>,
) {
    // A `?` nested in the value of a statement is bound first (bugs #128, #130), and what an
    // arm of a conditional value that leaves finds made is bound before it.
    let mut steps = Steps { context: &mut *context, statements: Vec::new() };
    super::nested_tries::hoist_statement(statement, &mut steps);
    for mut hoisted in std::mem::take(&mut steps.statements) {
        steps.hold_all(values_mut(&mut hoisted));
        steps.statements.push(hoisted);
    }
    steps.hold_all(values_mut(statement));
    generated.append(&mut steps.statements);
    match statement {
        Stmt::OwnerDecl { initializer, .. } | Stmt::Return { value: Some(initializer), .. } => {
            let (prefix, expression) = normalize_expression(initializer, true, context);
            generated.extend(prefix);
            *initializer = expression;
        }
        Stmt::Expression { expression, .. } => {
            let (prefix, normalized) = normalize_expression(expression, true, context);
            generated.extend(prefix);
            *expression = normalized;
        }
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            let quiet = target.indexes().into_iter().all(is_pure_scalar);
            let (prefix, expression) = normalize_expression(value, quiet, context);
            generated.extend(prefix);
            *value = expression;
        }
        Stmt::If { condition, then_branch, else_branch, .. } => {
            normalize_if(condition, then_branch, else_branch, context, generated)
        }
        Stmt::Loop(block) | Stmt::Block(block) => normalize_block(block, context),
        Stmt::ForRange { start, end, body, .. } => {
            normalize_for_range(start, end, body, context, generated)
        }
        Stmt::ForArray { collection, body, .. } => {
            normalize_for_array(collection, body, context, generated)
        }
        Stmt::Return { value: None, .. }
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Drop { .. } => {}
    }
}

/// The expressions that `statement` evaluates before any block of it, in
/// evaluation order.
pub(super) fn values_mut(statement: &mut Stmt) -> Vec<&mut Expr> {
    match statement {
        Stmt::OwnerDecl { initializer: value, .. }
        | Stmt::Expression { expression: value, .. }
        | Stmt::Return { value: Some(value), .. }
        | Stmt::If { condition: value, .. }
        | Stmt::ForArray { collection: value, .. } => vec![value],
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            let mut values = target.indexes_mut();
            values.push(value);
            values
        }
        Stmt::ForRange { start, end, .. } => vec![start, end],
        Stmt::Return { value: None, .. }
        | Stmt::Loop(_)
        | Stmt::Block(_)
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Drop { .. } => Vec::new(),
    }
}

fn normalize_if(
    condition: &mut Expr,
    then_branch: &mut Block,
    else_branch: &mut Option<IfBranch>,
    context: &mut NormalizationContext<'_>,
    generated: &mut Vec<Stmt>,
) {
    let (prefix, expression) = normalize_expression(condition, true, context);
    generated.extend(prefix);
    *condition = expression;
    normalize_block(then_branch, context);
    match else_branch {
        Some(IfBranch::Block(block)) => normalize_block(block, context),
        Some(IfBranch::ElseIf(nested)) => {
            for block in super::conditional_tries::arm_blocks(nested, context) {
                normalize_block(block, context);
            }
        }
        None => {}
    }
}

fn normalize_for_range(
    start: &mut Expr,
    end: &mut Expr,
    body: &mut Block,
    context: &mut NormalizationContext<'_>,
    generated: &mut Vec<Stmt>,
) {
    let quiet = is_pure_scalar(start);
    let (prefix, expression) = normalize_expression(start, true, context);
    generated.extend(prefix);
    *start = expression;
    let (prefix, expression) = normalize_expression(end, quiet, context);
    generated.extend(prefix);
    *end = expression;
    normalize_block(body, context);
}

fn normalize_for_array(
    collection: &mut Expr,
    body: &mut Block,
    context: &mut NormalizationContext<'_>,
    generated: &mut Vec<Stmt>,
) {
    let (prefix, expression) = normalize_expression(collection, true, context);
    generated.extend(prefix);
    *collection = expression;
    normalize_block(body, context);
}

/// `expression` with its scalar arguments held in generated locals, and the
/// declarations of these. `quiet` holds when nothing that the statement
/// evaluates before `expression` acts.
fn normalize_expression(
    expression: &mut Expr,
    quiet: bool,
    context: &mut NormalizationContext<'_>,
) -> (Vec<Stmt>, Expr) {
    let Expr::Call { callee, arguments, .. } = expression else {
        return (Vec::new(), expression.clone());
    };
    let mut prefix = Vec::new();
    materialize_arguments(callee, arguments, quiet, context, &mut prefix);
    (prefix, expression.clone())
}

/// REQ-OWN-0066, REQ-OWN-0067: a generated `erg` local is passed as `abs` and is local to the call.
/// REQ-OWN-0068: it never changes the ownership state of an input binding. REQ-CLEAN-0072: it is
/// released with the call scope. An argument behind one that acts is evaluated where it stands
/// (REQ-CG-0038).
///
/// REQ-CG-0048: the value of the argument keeps its identity as the initializer of the local;
/// the declaration of the local and the read of it are new nodes.
fn materialize_arguments(
    callee: &str,
    arguments: &mut [Argument],
    mut quiet: bool,
    context: &mut NormalizationContext<'_>,
    prefix: &mut Vec<Stmt>,
) {
    let Some(parameters) = context.signatures.get(callee) else { return };
    for (index, argument) in arguments.iter_mut().enumerate() {
        let pure = is_pure_scalar(&argument.expression);
        let first = quiet;
        quiet &= pure;
        let Some(parameter) = argument_parameter(argument, index, parameters) else { continue };
        if !first
            || !pure
            || argument.role != Some(Role::Abs)
            || parameter.role != Role::Abs
            || !is_scalar_type(&parameter.ty)
            || matches!(&argument.expression, Expr::Identifier { name, .. } if !context.constants.contains(name))
        {
            continue;
        }
        let name = context.generated_name();
        let initializer = argument.expression.clone();
        let span = expression_span(&initializer);
        prefix.push(Stmt::OwnerDecl {
            origin: BindingOrigin::Analysis,
            role: Role::Erg,
            name: name.clone(),
            ty: Some(parameter.ty.clone()),
            resolved_type: None,
            initializer,
            span,
            id: context.node_id(),
        });
        argument.expression = Expr::Identifier { name, span, id: context.node_id() };
    }
}

fn argument_parameter<'a>(
    argument: &Argument,
    index: usize,
    parameters: &'a [ParameterSpec],
) -> Option<&'a ParameterSpec> {
    argument
        .name
        .as_ref()
        .and_then(|name| parameters.iter().find(|parameter| parameter.name == *name))
        .or_else(|| parameters.get(index))
}

fn is_scalar_type(name: &str) -> bool {
    matches!(
        name,
        "Int"
            | "Bool"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "f32"
            | "f64"
    )
}

/// Whether evaluating `expression` only computes a value from literals and
/// the reads of places.
pub(super) fn is_pure_scalar(expression: &Expr) -> bool {
    match expression {
        Expr::Integer { .. } | Expr::FloatLiteral { .. } | Expr::BoolLiteral { .. } => true,
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. }
        | Expr::FieldAccess { object: expression, .. } => is_pure_scalar(expression),
        Expr::Binary { left, right, .. } => is_pure_scalar(left) && is_pure_scalar(right),
        Expr::Index { target, index, .. } => is_pure_scalar(target) && is_pure_scalar(index),
        Expr::Identifier { .. } => true,
        _ => false,
    }
}

fn type_name(value: &TypeName) -> String {
    if value.arguments.is_empty() {
        value.name.clone()
    } else {
        format!(
            "{}[{}]",
            value.name,
            value.arguments.iter().map(type_name).collect::<Vec<_>>().join(",")
        )
    }
}
