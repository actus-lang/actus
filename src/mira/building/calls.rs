//! What a call means: its participants in the order in which they are written, and then the action
//! of its callee.

use crate::ast::{Argument as WrittenArgument, DispatchMode, Expr, HeldType, NodeId, Role};
use crate::lexer::SourceSpan;
use crate::mira::action::{Argument, Origin, Parameter, StatementKind};
use crate::mira::place::{Place, contents};
use crate::semantic::{Callee, LanguageAction, NodeYield, Resolution, ResolvedCall};

use super::actions::Making;
use super::bodies::{BodyBuilder, MissingRecord, Stop, role_of};
use super::choices::{Receiver, is_choice};
use super::operands::Taking;
use super::places::is_place;

impl BodyBuilder<'_> {
    /// The call `node` with its participants ready: they are evaluated in the order in which they
    /// are written, and take part in the order of the parameters that they stand for.
    /// REQ-CG-0106, REQ-CG-0107
    pub(super) fn call(
        &mut self,
        node: NodeId,
        written: &[WrittenArgument],
        span: SourceSpan,
    ) -> Result<Making, Stop> {
        let Some(Resolution::Call(ResolvedCall { callee, parameters })) = self.named.of_node(node)
        else {
            return Err(MissingRecord { what: "the callee of a call", span }.into());
        };
        let mut declared = Vec::new();
        for (argument, place) in written.iter().zip(parameters) {
            let given = self.value_of(&argument.expression)?;
            let parameter = self.parameter(callee, *place, given);
            declared.push(
                parameter.ok_or(MissingRecord { what: "the parameter of an argument", span })?,
            );
        }
        let takings = declared.iter().map(Taking::of_parameter);
        let parts = written.iter().map(|argument| &argument.expression).zip(takings);
        let operands = self.arguments(&parts.collect::<Vec<_>>())?;
        let arguments = operands.into_iter().zip(declared);
        let arguments = arguments.map(|(operand, parameter)| Argument { operand, parameter });
        let mut arguments = parameters.iter().zip(arguments).collect::<Vec<_>>();
        arguments.sort_by_key(|(place, _)| **place);
        let arguments = arguments.into_iter().map(|(_, argument)| argument).collect();
        Ok(Making::Call { callee: callee.clone(), arguments })
    }

    /// What `callee` declares for its parameter at `place`. An action of the language that takes
    /// values of several types has the type that is `given` to it, and observes it when it is no
    /// scalar and the action names no role.
    /// REQ-CG-0091, REQ-CG-0094
    fn parameter(&self, callee: &Callee, place: usize, given: HeldType) -> Option<Parameter> {
        let (role, ty, dispatch) = match (self.callees.signature_of(callee), callee) {
            (Some(signature), _) => {
                let (_, role, ty) = signature.params.get(place)?;
                let dispatch = signature.dynamic_params.get(place).copied();
                let dispatch = dispatch.unwrap_or(DispatchMode::Static);
                (role.clone(), HeldType::of(ty).ok()?.ty, dispatch)
            }
            (None, Callee::Language(action)) => {
                let role = action.roles().get(place)?.clone().unwrap_or(Role::Abs);
                (role, given.ty, DispatchMode::Static)
            }
            (None, _) => return None,
        };
        Some(Parameter { role: role_of(&self.body, ty, role), ty, dispatch })
    }

    /// Evaluates `expression`, whose value nothing takes: what it names stays where it is, in each
    /// arm of a choice too.
    /// REQ-CG-0073
    pub(super) fn unread(&mut self, expression: &Expr) -> Result<(), Stop> {
        if is_choice(expression) {
            return self.choice(expression, &Receiver::Nobody);
        }
        if self.handed(expression.id()) == NodeYield::Nothing {
            return self.performed(expression);
        }
        if let Some(pack) = self.pack_around(expression) {
            return self.unread(pack);
        }
        let stays = is_place(expression) || matches!(expression, Expr::Borrow { .. });
        let taking = if stays { Taking::Observed(None) } else { Taking::Whole };
        self.temporary_value(expression, taking).map(|_| ())
    }

    /// The pack whose array field `expression` names. The field is bits of the pack and lies nowhere
    /// as an array, so who only names it names the pack.
    /// REQ-CG-0076
    fn pack_around<'e>(&self, expression: &'e Expr) -> Option<&'e Expr> {
        match expression {
            Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => {
                self.pack_around(expression)
            }
            Expr::FieldAccess { object, .. } => {
                let NodeYield::Value(held) = self.handed(expression.id()) else { return None };
                let NodeYield::Value(owner) = self.handed(object.id()) else { return None };
                let owner = contents(owner).unwrap_or(owner);
                let is_array = !self.body.is_value(held.ty) && self.declarations.is_pack(owner.ty);
                is_array.then_some(&**object)
            }
            _ => None,
        }
    }

    /// Performs `expression`, which hands nothing over. A `drop` of a value ends it.
    fn performed(&mut self, expression: &Expr) -> Result<(), Stop> {
        let (arguments, span, id) = match expression {
            Expr::Call { arguments, span, id, .. } => (arguments, span, id),
            Expr::Try { expression, span, .. } => {
                return self.tried(expression, *span).map(|_| ());
            }
            _ => {
                let span = expression.span();
                return Err(MissingRecord { what: "the action of an expression", span }.into());
            }
        };
        let named = self.named.of_node(*id);
        let ends = matches!(named, Some(Resolution::Call(call))
            if call.callee == Callee::Language(LanguageAction::Drop));
        if let ([ended], true) = (arguments.as_slice(), ends) {
            let place = match is_place(&ended.expression) {
                true => self.place(&ended.expression)?,
                false => Place::whole(self.temporary_value(&ended.expression, Taking::Whole)?),
            };
            return self.ended(place, *span);
        }
        let made = self.call(*id, arguments, *span)?;
        self.put(None, made, *span);
        Ok(())
    }

    /// Ends the owner at `place`. A value has nothing to end.
    pub(super) fn ended(&mut self, place: Place, span: SourceSpan) -> Result<(), Stop> {
        let held =
            place.held(&self.body).ok_or(MissingRecord { what: "the value that ends", span })?;
        if !self.body.is_value(held.ty) {
            self.act(StatementKind::End(place), span, Origin::Written);
        }
        Ok(())
    }
}
