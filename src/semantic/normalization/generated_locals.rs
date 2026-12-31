use std::collections::BTreeSet;

use crate::ast::{Block, Expr, IfBranch, NodeId, NodeIds, Stmt, TopLevelDecl};

use super::declared_parts::DeclaredParts;
use super::evaluation_steps::Steps;

pub(super) struct NormalizationContext<'a> {
    constants: &'a BTreeSet<String>,
    pub(in crate::semantic) declared: &'a DeclaredParts,
    counter: usize,
    used_names: BTreeSet<String>,
    /// The generated locals declared so far.
    generated: BTreeSet<String>,
    /// REQ-CG-0048: the identities of the verb or the method being normalized, which the
    /// statements and the expressions that the normalization adds to it take theirs from.
    pub(in crate::semantic) node_ids: NodeIds,
}

impl NormalizationContext<'_> {
    /// A name for a new generated local, which no source name and no earlier
    /// generated local uses.
    pub(in crate::semantic) fn generated_name(&mut self) -> String {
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
        if let Stmt::OwnerDecl { origin, name, .. } = statement
            && origin.is_generated()
        {
            self.generated.insert(name.clone());
        }
    }
}

pub(crate) fn normalize_program(program: &crate::ast::Program) -> crate::ast::Program {
    let constants = constant_names(program);
    let declared = DeclaredParts::of(program);
    let mut normalized = program.clone();
    super::parentheses::remove_parentheses(&mut normalized);
    super::conditional_reads::distribute_reads(&mut normalized, &declared);
    normalized.rewrite(&mut super::conditional_reads::ObservedParts { declared: &declared });
    let mut context = NormalizationContext {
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
                crate::semantic::written_names::collect_written_names(&verb.body, &mut names);
            }
            TopLevelDecl::Perform(perform) => {
                for method in &perform.methods {
                    names.insert(method.name.clone());
                    names.extend(method.params.iter().map(|param| param.name.clone()));
                    crate::semantic::written_names::collect_written_names(&method.body, &mut names);
                }
            }
            _ => {}
        }
    }
    names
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

fn normalize_block(block: &mut Block, context: &mut NormalizationContext<'_>) {
    let statements = std::mem::take(&mut block.statements);
    let mut normalized = Vec::with_capacity(statements.len());
    for mut statement in statements {
        context.record_generated_local(&statement);
        let mut generated = Vec::new();
        normalize_statement(&mut statement, context, &mut generated);
        // The arms of a conditional value are blocks of their own (bug #130).
        for owner in generated.iter_mut().chain(std::iter::once(&mut statement)) {
            for block in super::tries::value_blocks(owner, context) {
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
    super::tries::hoist_statement(statement, &mut steps);
    for mut hoisted in std::mem::take(&mut steps.statements) {
        steps.hold_all(values_mut(&mut hoisted));
        steps.statements.push(hoisted);
    }
    steps.hold_all(values_mut(statement));
    generated.append(&mut steps.statements);
    match statement {
        Stmt::If { then_branch, else_branch, .. } => {
            normalize_block(then_branch, context);
            normalize_else(else_branch, context);
        }
        Stmt::Loop(block)
        | Stmt::Block(block)
        | Stmt::ForRange { body: block, .. }
        | Stmt::ForArray { body: block, .. } => normalize_block(block, context),
        Stmt::OwnerDecl { .. }
        | Stmt::Return { .. }
        | Stmt::Expression { .. }
        | Stmt::Assignment { .. }
        | Stmt::CompoundAssignment { .. }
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
        | Stmt::Return { value, .. }
        | Stmt::If { condition: value, .. }
        | Stmt::ForArray { collection: value, .. } => vec![value],
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            let mut values = target.indexes_mut();
            values.push(value);
            values
        }
        Stmt::ForRange { start, end, .. } => vec![start, end],
        Stmt::Loop(_)
        | Stmt::Block(_)
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Drop { .. } => Vec::new(),
    }
}

fn normalize_else(else_branch: &mut Option<IfBranch>, context: &mut NormalizationContext<'_>) {
    match else_branch {
        Some(IfBranch::Block(block)) => normalize_block(block, context),
        Some(IfBranch::ElseIf(nested)) => {
            for block in super::tries::arm_blocks(nested, context) {
                normalize_block(block, context);
            }
        }
        None => {}
    }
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
