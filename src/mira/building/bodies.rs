//! One body for each callable of a program.

use std::fmt;

use crate::ast::{
    Expr, HeldType, Holding, NodeId, Owner, OwnerBody, ReturnAccess, Role, TypeId, VerbDecl,
    returns_value,
};
use crate::lexer::SourceSpan;
use crate::mira::action::{Origin, TerminatorKind};
use crate::mira::body::{Block, Body, Local, LocalId, LocalKind};
use crate::mira::declarations::Declarations;
use crate::mira::ends::Ends;
use crate::semantic::{
    Analysis, BodyResolutions, BodyTypes, CallableId, DeclaredCallees, NodeYield, Resolution,
    ResolvedVariant,
};

use super::actions::OpenBlock;
use super::choices::{Receiver, is_choice};
use super::loops::OpenLoop;
use super::releases::with_ends;
use super::scopes::{Scope, Turn};

/// Something that the builder needs and that the records of an accepted program always give. That
/// it is not there is a fault of the compiler and never of the program.
/// REQ-CG-0105
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MissingRecord {
    /// What is not there, as a report names it.
    pub what: &'static str,
    pub span: SourceSpan,
}

impl fmt::Display for MissingRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { what, span } = self;
        write!(formatter, "{what} is missing at {}..{}", span.start, span.end)
    }
}

/// Why the value of an expression is not there.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stop {
    /// Control has left the expression on every path, and its actions until there are written.
    /// REQ-CG-0051
    Left,
    Missing(MissingRecord),
}

impl From<MissingRecord> for Stop {
    fn from(missing: MissingRecord) -> Self {
        Self::Missing(missing)
    }
}

/// A callable of a program, as a report names it, and its body.
pub type BuiltBody = (String, Result<Body, MissingRecord>);

/// The bodies of the callables that `analysis` judged, in the order of the program.
/// REQ-CG-0097, REQ-CG-0105, REQ-CG-0114
pub fn bodies_of(analysis: &Analysis) -> Vec<BuiltBody> {
    let declarations = Declarations::of(analysis);
    let mut bodies = Vec::new();
    for owner in analysis.program.owners() {
        if let Some(verb) = callable_of(&owner) {
            let name = format!("{} ({})", owner.name, owner.id);
            bodies.push((name, body_of(analysis, &declarations, (&owner, verb))));
        }
    }
    bodies
}

/// The gate of the bodies. The body of every callable of an accepted program is built and keeps
/// every rule of a body; anything else is a fault of the compiler, and a build with debug
/// assertions stops at it.
/// REQ-CG-0102, REQ-CG-0114
pub(crate) fn assert_bodies_hold(analysis: &Analysis) {
    if !cfg!(debug_assertions) {
        return;
    }
    let declarations = Declarations::of(analysis);
    let mut faults = Vec::new();
    for (name, built) in bodies_of(analysis) {
        match built {
            Ok(body) => {
                let broken = body.faults(&declarations);
                faults.extend(broken.iter().map(|fault| format!("{name}: {fault}\n{body}")));
            }
            Err(missing) => faults.push(format!("{name}: {missing}")),
        }
    }
    assert!(
        faults.is_empty(),
        "internal compiler error: the bodies break their rules (REQ-CG-0114):\n{}",
        faults.join("\n")
    );
}

/// The callable that `owner` is; `None` for a constant, for a pack, and for a method of another
/// module, which is judged with that module.
fn callable_of<'a>(owner: &Owner<'a>) -> Option<&'a VerbDecl> {
    match owner.body {
        OwnerBody::Verb(verb) => Some(verb),
        OwnerBody::Method { perform, method } if !perform.module_import => Some(method),
        OwnerBody::Method { .. } | OwnerBody::Constant(_) | OwnerBody::Pack(_) => None,
    }
}

/// The body of the callable `owner`, which is declared as `verb`.
fn body_of<'a>(
    analysis: &'a Analysis,
    declarations: &'a Declarations<'a>,
    (owner, verb): (&Owner<'_>, &'a VerbDecl),
) -> Result<Body, MissingRecord> {
    let missing = |what| MissingRecord { what, span: verb.span };
    let callable = analysis.bodies.get(&owner.id).ok_or(missing("the identity of a callable"))?;
    let types = analysis.types.body(owner.id).ok_or(missing("what the nodes hand over"))?;
    let named = analysis.resolutions.body(owner.id).ok_or(missing("what the nodes name"))?;
    let declared = declared_body(callable.clone(), owner.name.to_string(), verb);
    let builder = BodyBuilder {
        declarations,
        callees: &analysis.callees,
        verb,
        types,
        named,
        body: declared.ok_or(missing("the type of a parameter or of the result"))?,
        blocks: Vec::new(),
        open: None,
        scopes: Vec::new(),
        turns: Vec::new(),
        loops: Vec::new(),
    };
    builder.built()
}

/// The body of `verb` with its result and its parameters and without an action.
/// REQ-CG-0098
fn declared_body(callable: CallableId, name: String, verb: &VerbDecl) -> Option<Body> {
    let numeric = verb.generic_parameters.iter().filter(|parameter| {
        parameter.bounds.iter().chain(&parameter.bound).any(|bound| bound.name == "Numeric")
    });
    let mut body = Body {
        callable,
        name,
        span: verb.span,
        numeric_parameters: numeric.map(|parameter| parameter.name.clone()).collect(),
        locals: Vec::new(),
        blocks: Vec::new(),
    };
    let result = verb.return_type.as_ref();
    if let Some(result) = result.filter(|result| returns_value(Some(&result.ty))) {
        let role = match result.access {
            ReturnAccess::Owned => Role::Erg,
            ReturnAccess::Abs => Role::Abs,
        };
        let ty = HeldType::of(&result.ty).ok()?.ty;
        let role = role_of(&body, ty, role);
        body.locals.push(Local { kind: LocalKind::Result, ty, role, span: result.span });
    }
    for parameter in &verb.params {
        let ty = HeldType::of(&parameter.ty).ok()?.ty;
        let role = role_of(&body, ty, parameter.role.clone());
        let kind =
            LocalKind::Parameter { name: parameter.name.clone(), dispatch: parameter.dispatch };
        body.locals.push(Local { kind, ty, role, span: parameter.span });
    }
    Some(body)
}

/// The role of a participant of the type `ty` that is declared with `role`: a value has none,
/// unless it is lent.
/// REQ-CG-0098
pub(super) fn role_of(body: &Body, ty: TypeId, role: Role) -> Option<Role> {
    (role == Role::Ins || !body.is_value(ty)).then_some(role)
}

/// The body of one callable while its actions are written down.
pub(super) struct BodyBuilder<'a> {
    pub(super) declarations: &'a Declarations<'a>,
    /// What the callees of the program declare (REQ-CG-0091).
    pub(super) callees: &'a DeclaredCallees,
    /// The callable as it is declared.
    verb: &'a VerbDecl,
    /// What the nodes of the callable hand over (REQ-CG-0050).
    types: &'a BodyTypes,
    /// What the calls and the variants of the callable name (REQ-CG-0090, REQ-CG-0092).
    pub(super) named: &'a BodyResolutions,
    pub(super) body: Body,
    /// The blocks; `None` for one that has no terminator yet.
    pub(super) blocks: Vec<Option<Block>>,
    /// The block that takes the next action; `None` where control has left.
    pub(super) open: Option<OpenBlock>,
    /// The scopes that are open, the outermost first.
    pub(super) scopes: Vec<Scope>,
    /// The turns of the loops, and the block of the body, in the order in which they began.
    pub(super) turns: Vec<Turn>,
    /// The loops that are open, the outermost first.
    pub(super) loops: Vec<OpenLoop>,
}

impl BodyBuilder<'_> {
    /// Writes the actions of the verb. A body that control leaves at its end returns there.
    fn built(mut self) -> Result<Body, MissingRecord> {
        let verb = self.verb;
        let parameters = self.body.locals.iter().enumerate().filter_map(|(place, local)| {
            local.kind.name().map(|name| (name.to_owned(), LocalId(place)))
        });
        let parameters = parameters.collect();
        self.scopes.push(Scope::new(verb.span, parameters));
        let entry = self.new_block();
        self.enter(entry);
        match self.block(&verb.body) {
            Ok(()) | Err(Stop::Left) => {}
            Err(Stop::Missing(missing)) => return Err(missing),
        }
        if self.open.is_some() {
            let end = SourceSpan::new(verb.body.span.end, verb.body.span.end);
            self.terminate(TerminatorKind::Return, end, Origin::ScopeEnd(verb.body.span));
        }
        let blocks = self.blocks.into_iter().collect::<Option<Vec<_>>>();
        let mut blocks =
            blocks.ok_or(MissingRecord { what: "the end of a block", span: verb.span })?;
        Turn::write_storage(&self.turns, &self.body.locals, &mut blocks);
        Ok(with_ends(Body { blocks, ..self.body }, self.declarations))
    }

    /// Whether the end of an owner of the type `ty` acts.
    /// REQ-CG-0112
    pub(super) fn ends_by_action(&self, ty: TypeId) -> bool {
        let ends = Ends::of(self.declarations, &self.body);
        ends.act(HeldType { ty, holding: Holding::Owned })
    }

    /// Whether a drop contract ends an owner of the type `ty`.
    /// REQ-CLEAN-0107
    pub(super) fn ends_by_contract(&self, ty: TypeId) -> bool {
        Ends::of(self.declarations, &self.body).by_contract(ty)
    }

    /// What `node` hands over, as its record says. Where the instance of a generic verb gives `Void`
    /// to a type parameter, a value of that parameter is one without bytes.
    /// REQ-CG-0050, REQ-CG-0057
    pub(super) fn handed(&self, node: NodeId) -> NodeYield {
        match self.types.yield_of(node) {
            NodeYield::Nothing if self.verb.hands_over_void_at(node) => {
                NodeYield::Value(HeldType::owned_void())
            }
            handed => handed,
        }
    }

    /// The variant that the constructor or the pattern `node` names.
    /// REQ-CG-0092
    pub(super) fn variant_of(
        &self,
        node: NodeId,
        span: SourceSpan,
    ) -> Result<&ResolvedVariant, Stop> {
        match self.named.of_node(node) {
            Some(Resolution::Variant(named)) => Ok(named),
            _ => {
                Err(MissingRecord { what: "the variant of a constructor or a pattern", span }
                    .into())
            }
        }
    }

    /// What the participant that `node` introduces holds.
    /// REQ-CG-0052
    pub(super) fn held_by(&self, node: NodeId, span: SourceSpan) -> Result<HeldType, Stop> {
        match self.handed(node) {
            NodeYield::Value(held) => Ok(held),
            NodeYield::Nothing | NodeYield::Leaves { .. } => {
                Err(MissingRecord { what: "the value of a participant", span }.into())
            }
        }
    }

    /// The value that `expression` hands over. Where control leaves on every path through it, there
    /// is none, and what happens until then is written here.
    /// REQ-CG-0050, REQ-CG-0051
    pub(super) fn value_of(&mut self, expression: &Expr) -> Result<HeldType, Stop> {
        let span = expression.span();
        match self.handed(expression.id()) {
            NodeYield::Value(held) => return Ok(held),
            NodeYield::Nothing => {
                return Err(MissingRecord { what: "the value of an expression", span }.into());
            }
            NodeYield::Leaves { .. } => {}
        }
        if is_choice(expression) {
            self.choice(expression, &Receiver::Nobody)?;
        }
        for part in expression.evaluated_parts() {
            if !part.is_harmless_value() {
                self.unread(part)?;
            }
        }
        Err(MissingRecord { what: "the part of an expression that leaves", span }.into())
    }
}
