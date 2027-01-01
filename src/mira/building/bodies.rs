//! One body for each callable of a program.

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

/// A form that has no actions yet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Unbuilt {
    pub form: &'static str,
    pub span: SourceSpan,
}

/// Why the value of an expression is not there.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stop {
    /// Control has left the expression on every path, and its actions until there are written.
    /// REQ-CG-0051
    Left,
    Unbuilt(Unbuilt),
}

impl From<Unbuilt> for Stop {
    fn from(unbuilt: Unbuilt) -> Self {
        Self::Unbuilt(unbuilt)
    }
}

/// A callable of a program, as a report names it, and its body.
pub type BuiltBody = (String, Result<Body, Unbuilt>);

/// The bodies of the callables that `analysis` judged, in the order of the program.
/// REQ-CG-0097, REQ-CG-0105
pub fn bodies_of(analysis: &Analysis) -> Vec<BuiltBody> {
    let declarations = Declarations::of(analysis);
    let owners = analysis.program.owners();
    owners.filter_map(|owner| body_of(analysis, &declarations, &owner)).collect()
}

/// The body of `owner`; `None` for a constant, for a pack, and for a method of another module,
/// which is judged with that module.
fn body_of(
    analysis: &Analysis,
    declarations: &Declarations<'_>,
    owner: &Owner<'_>,
) -> Option<BuiltBody> {
    let verb = match owner.body {
        OwnerBody::Verb(verb) => verb,
        OwnerBody::Method { perform, method } if !perform.module_import => method,
        OwnerBody::Method { .. } | OwnerBody::Constant(_) | OwnerBody::Pack(_) => return None,
    };
    let callable = analysis.bodies.get(&owner.id)?.clone();
    let types = analysis.types.body(owner.id)?;
    let named = analysis.resolutions.body(owner.id)?;
    let builder = BodyBuilder {
        declarations,
        callees: &analysis.callees,
        types,
        named,
        body: declared_body(callable, owner.name.to_string(), verb)?,
        blocks: Vec::new(),
        open: None,
        scopes: Vec::new(),
        turns: Vec::new(),
        loops: Vec::new(),
    };
    Some((format!("{} ({})", owner.name, owner.id), builder.built(verb)))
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
        let kind = LocalKind::Parameter { name: parameter.name.clone() };
        body.locals.push(Local { kind, ty, role, span: parameter.span });
    }
    Some(body)
}

/// The role of a participant of the type `ty` that is declared with `role`: a scalar has none,
/// unless it is lent.
/// REQ-CG-0098
pub(super) fn role_of(body: &Body, ty: TypeId, role: Role) -> Option<Role> {
    (role == Role::Ins || !body.is_scalar(ty)).then_some(role)
}

/// The body of one callable while its actions are written down.
pub(super) struct BodyBuilder<'a> {
    pub(super) declarations: &'a Declarations<'a>,
    /// What the callees of the program declare (REQ-CG-0091).
    pub(super) callees: &'a DeclaredCallees,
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
    /// Writes the actions of `verb`. A body that control leaves at its end returns there.
    fn built(mut self, verb: &VerbDecl) -> Result<Body, Unbuilt> {
        let parameters = self.body.locals.iter().enumerate().filter_map(|(place, local)| {
            local.kind.name().map(|name| (name.to_owned(), LocalId(place)))
        });
        let parameters = parameters.collect();
        self.scopes.push(Scope::new(verb.span, parameters));
        let entry = self.new_block();
        self.enter(entry);
        match self.block(&verb.body) {
            Ok(()) | Err(Stop::Left) => {}
            Err(Stop::Unbuilt(unbuilt)) => return Err(unbuilt),
        }
        if self.open.is_some() {
            let end = SourceSpan::new(verb.body.span.end, verb.body.span.end);
            self.terminate(TerminatorKind::Return, end, Origin::ScopeEnd(verb.body.span));
        }
        let blocks = self.blocks.into_iter().collect::<Option<Vec<_>>>();
        let mut blocks =
            blocks.ok_or(Unbuilt { form: "a block without an end", span: verb.span })?;
        Turn::write_storage(&self.turns, &self.body.locals, &mut blocks);
        Ok(with_ends(Body { blocks, ..self.body }, self.declarations))
    }

    /// Whether the end of an owner of the type `ty` acts.
    /// REQ-CG-0112
    pub(super) fn ends_by_action(&self, ty: TypeId) -> bool {
        let ends = Ends { types: self.declarations, body: &self.body };
        ends.act(HeldType { ty, holding: Holding::Owned })
    }

    /// Whether a drop contract ends an owner of the type `ty`.
    /// REQ-CLEAN-0107
    pub(super) fn ends_by_contract(&self, ty: TypeId) -> bool {
        Ends { types: self.declarations, body: &self.body }.by_contract(ty)
    }

    /// What `node` hands over, as its record says.
    /// REQ-CG-0050
    pub(super) fn handed(&self, node: NodeId) -> NodeYield {
        self.types.yield_of(node)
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
            _ => Err(Unbuilt { form: "a variant without a record", span }.into()),
        }
    }

    /// What the participant that `node` introduces holds.
    /// REQ-CG-0052
    pub(super) fn held_by(&self, node: NodeId, span: SourceSpan) -> Result<HeldType, Stop> {
        match self.handed(node) {
            NodeYield::Value(held) => Ok(held),
            NodeYield::Nothing | NodeYield::Leaves { .. } => {
                Err(Unbuilt { form: "a participant without a value", span }.into())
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
                return Err(Unbuilt { form: "a node that hands over nothing", span }.into());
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
        Err(Unbuilt { form: "a node that control does not leave", span }.into())
    }
}
