//! What the callees of a program declare: the one way from a callee to its signature.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::ast::{
    DeclarationId, DispatchMode, GenericParam, HeldType, Holding, IntrinsicVerb, PerformDecl,
    ReturnAccess, Role, RoleDecl, RoleId, TypeId, TypeName,
};
use crate::lexer::SourceSpan;
use crate::semantic::TypeSubstitution;
use crate::semantic::calls::VerbSignature;
use crate::semantic::dynamic::role_method_signature;

use super::callable::{CallableId, MethodId};
use super::model::{Callee, LanguageAction};

/// The signatures of the verbs, of the methods of the roles and of the methods that the types
/// perform, each by the identity of what declares it.
/// REQ-CG-0091
#[derive(Clone, Debug, Default)]
pub(crate) struct DeclaredCallees {
    /// By the declaration of the verb and the type arguments of an instance of it; a generic verb
    /// as it is written has none.
    verbs: BTreeMap<(DeclarationId, Vec<HeldType>), VerbSignature>,
    role_methods: BTreeMap<MethodId, VerbSignature>,
    performed: BTreeMap<(MethodId, TypeId), VerbSignature>,
    /// The actions of the language that a library declares as a verb, with what it declares.
    actions: BTreeMap<LanguageAction, VerbSignature>,
}

impl DeclaredCallees {
    /// Notes the verb or the C function that `signature` belongs to; `given` holds the type
    /// arguments of an instance.
    pub(in crate::semantic) fn declare_verb(
        &mut self,
        signature: &VerbSignature,
        given: Option<Vec<HeldType>>,
    ) {
        if signature.intrinsic == Some(IntrinsicVerb::Box) {
            self.actions.insert(LanguageAction::Box, signature.clone());
        }
        if let (Some(identity), Some(given)) = (signature.identity, given) {
            self.verbs.entry((identity, given)).or_insert_with(|| signature.clone());
        }
    }

    /// Notes the methods of `role`.
    pub(in crate::semantic) fn declare_role(&mut self, role: &RoleDecl) {
        let Some(identity) = role.identity.and_then(RoleId::declared) else { return };
        for method in &role.methods {
            let id = MethodId { role: identity, name: method.name.clone() };
            self.role_methods.insert(id, role_method_signature(method));
        }
    }

    /// Notes the methods that `perform` performs for the type `performer`.
    pub(in crate::semantic) fn declare_performed(
        &mut self,
        perform: &PerformDecl,
        performer: TypeId,
    ) {
        let Some(role) = perform.role else { return };
        for method in &perform.methods {
            let id = MethodId { role, name: method.name.clone() };
            self.performed.insert((id, performer), method.signature());
        }
    }

    /// REQ-CG-0091: the signature of `callee`, with its type arguments in the place of the type
    /// parameters and with the type that takes part as `self`. `None` for a callee that nothing
    /// declares, and for an action of the language whose parameters take the types of what they
    /// are given.
    pub(in crate::semantic) fn signature_of(
        &self,
        callee: &Callee,
    ) -> Option<Cow<'_, VerbSignature>> {
        match callee {
            Callee::Callable(CallableId::Verb { verb, type_arguments }) => {
                let instance = self.verbs.get(&(*verb, type_arguments.clone()));
                let written =
                    || instantiated(self.verbs.get(&(*verb, Vec::new()))?, type_arguments);
                instance.map(Cow::Borrowed).or_else(|| written().map(Cow::Owned))
            }
            Callee::Callable(CallableId::Performed { method, target }) => {
                self.performed.get(&(method.clone(), *target)).map(Cow::Borrowed)
            }
            Callee::Bound { method, parameter } => {
                Some(Cow::Owned(received_by(self.role_methods.get(method)?, *parameter)))
            }
            Callee::Dynamic { method } => {
                let role = method.role.declaration()?;
                Some(Cow::Owned(received_by(self.role_methods.get(method)?, role)))
            }
            Callee::Language(action) => action.signature().map(Cow::Owned),
        }
    }

    /// The signature with the contracts that a call of `callee` is held to: the effects and the
    /// limits that its declaration states. `None` for an action that the language alone defines.
    /// REQ-CG-0095, REQ-EFF-0004
    pub(in crate::semantic) fn contracts_of(
        &self,
        callee: &Callee,
    ) -> Option<Cow<'_, VerbSignature>> {
        match callee {
            Callee::Language(action) => self.actions.get(action).map(Cow::Borrowed),
            _ => self.signature_of(callee),
        }
    }

    /// The type parameters that the verb `verb` declares.
    /// REQ-CG-0095
    pub(in crate::semantic) fn generic_parameters_of(
        &self,
        verb: DeclarationId,
    ) -> &[GenericParam] {
        self.verbs
            .get(&(verb, Vec::new()))
            .map_or(&[][..], |signature| signature.generic_parameters.as_slice())
    }
}

/// `declared`, the signature of a verb, with the types `given` to its type parameters.
fn instantiated(declared: &VerbSignature, given: &[HeldType]) -> Option<VerbSignature> {
    if declared.generic_parameters.len() != given.len() {
        return None;
    }
    let place = SourceSpan::new(0, 0);
    let given = given.iter().map(|held| held.type_name(place)).collect::<Vec<_>>();
    let types = TypeSubstitution::for_type("", &declared.generic_parameters, &given, place).ok()?;
    let mut signature = declared.clone();
    signature.generic_parameters = Vec::new();
    signature.params.iter_mut().for_each(|(_, _, ty)| *ty = types.apply(ty));
    signature.return_type_name = signature.return_type_name.map(|result| types.apply(&result));
    Some(signature)
}

/// `method`, a method of a role, whose `self` is of the type that `receiver` declares: the role
/// writes `Self` there.
fn received_by(method: &VerbSignature, receiver: DeclarationId) -> VerbSignature {
    let mut signature = method.clone();
    let ty = TypeId::intern(receiver, &[]);
    let receiver = HeldType { ty, holding: Holding::Owned }.type_name(SourceSpan::new(0, 0));
    if let Some(parameter) = signature.params.first_mut() {
        parameter.2 = receiver;
    }
    signature.dynamic_params.first_mut().into_iter().for_each(|mode| *mode = DispatchMode::Static);
    signature
}

impl LanguageAction {
    /// The signature of an action whose parameters and whose result have one type each, whatever
    /// the action is given.
    fn signature(self) -> Option<VerbSignature> {
        let place = SourceSpan::new(0, 0);
        let builtin = |name: &str| TypeName::builtin(name, Vec::new(), None, place);
        let buffer = || ("buffer".to_owned(), Role::Abs, builtin("Buffer"));
        let bound = |name: &str| (name.to_owned(), Role::Abs, builtin("Int"));
        let (parameters, result, access) = match self {
            Self::Flush => (Vec::new(), None, None),
            Self::SizeOf(_) | Self::AlignOf(_) => {
                (Vec::new(), Some("u64"), Some(ReturnAccess::Owned))
            }
            Self::BufferLength => (vec![buffer()], Some("Int"), Some(ReturnAccess::Owned)),
            Self::RawSlice => {
                let parameters = vec![buffer(), bound("start"), bound("length")];
                (parameters, Some("Buffer"), Some(ReturnAccess::Abs))
            }
            Self::Print { .. }
            | Self::Append
            | Self::Crc32
            | Self::Crc32Matches
            | Self::ValidateFixedFrame
            | Self::Copy
            | Self::Drop
            | Self::Box
            | Self::Place
            | Self::MakeArray
            | Self::MakeArena => return None,
        };
        let mut signature = VerbSignature::of_action(parameters);
        signature.return_type_name = result.map(builtin);
        signature.return_access = access;
        Some(signature)
    }
}
