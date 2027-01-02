use crate::ast::{Param, PrimitiveType, ReturnAccess, ReturnType, Role, TypeName, VerbDecl};

use super::abi::BackendEnumLayout;
use super::{
    BackendBodyProvider, BackendContractError, BackendFunction, BackendLayout, BackendParameter,
    BackendPassingMode, BackendReturn, BackendReturnMode, BackendTargetContext, BackendValueType,
    SymbolIdentity, SymbolKind, lower_verb_body,
};

pub trait BackendLayoutProvider {
    fn layout_for(&self, type_name: &TypeName) -> Option<BackendLayout>;

    /// The storage of an element of type `type_name` in an array: what a view of a value stores
    /// when the element is one, and the value otherwise.
    /// REQ-CG-0088
    fn element_layout_for(&self, type_name: &TypeName) -> Option<BackendLayout> {
        self.layout_for(type_name)
    }

    fn field_for(&self, _type_name: &TypeName, _field: &str) -> Option<BackendFieldLayout> {
        None
    }

    fn packed_field_for(
        &self,
        _type_name: &TypeName,
        _field: &str,
    ) -> Option<BackendPackedFieldLayout> {
        None
    }

    /// Whether the type is a pack, whose fields are bits of one storage value.
    fn is_pack(&self, _type_name: &TypeName) -> bool {
        false
    }

    /// Whether a value of the type may hold a view of another participant.
    fn holds_view(&self, _type_name: &TypeName) -> bool {
        true
    }

    /// The key by which the program finds what it declares for a type: one key for one type,
    /// whichever way the type is spelled.
    fn type_key(&self, type_name: &TypeName) -> String {
        type_name.canonical_lookup_key()
    }

    fn enum_layout_for(&self, _type_name: &TypeName) -> Option<BackendEnumLayout> {
        None
    }

    fn enum_variant(&self, _type_name: &TypeName, _variant: &str) -> Option<(u32, bool)> {
        None
    }

    fn enum_variant_payload_fields(
        &self,
        _type_name: &TypeName,
        _variant: &str,
    ) -> Option<Vec<BackendEnumPayloadField>> {
        None
    }

    fn type_for_layout(&self, _layout: BackendLayout) -> Option<TypeName> {
        None
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackendFieldLayout {
    pub offset: u32,
    pub layout: BackendLayout,
    pub ty: TypeName,
    pub indirect: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackendEnumPayloadField {
    pub name: String,
    pub offset: u32,
    pub layout: BackendLayout,
    pub ty: TypeName,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackendPackedFieldLayout {
    pub storage: BackendLayout,
    pub bit_offset: u16,
    pub width: u8,
    pub big_endian: bool,
    pub scalar_ty: BackendValueType,
    pub ty: TypeName,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackendSignature {
    pub symbol: SymbolIdentity,
    pub parameters: Vec<BackendParameter>,
    pub return_value: BackendReturn,
}

impl BackendSignature {
    pub fn into_function(
        self,
        entry: super::BackendBlockId,
        blocks: Vec<super::BackendBlock>,
    ) -> BackendFunction {
        self.into_function_with_cleanup(entry, blocks, Vec::new())
    }

    pub fn into_function_with_cleanup(
        self,
        entry: super::BackendBlockId,
        blocks: Vec<super::BackendBlock>,
        cleanup: Vec<super::BackendCleanupPlan>,
    ) -> BackendFunction {
        BackendFunction {
            symbol: self.symbol,
            parameters: self.parameters,
            return_value: self.return_value,
            hosted_entry_return: false,
            entry,
            blocks,
            cleanup,
        }
    }
}

pub fn lower_verb(
    namespace: &str,
    verb: &VerbDecl,
    layouts: &impl BackendLayoutProvider,
    body_provider: &impl BackendBodyProvider,
    entry: super::BackendBlockId,
) -> Result<BackendFunction, BackendContractError> {
    let signature = lower_verb_signature(namespace, verb, layouts)?;
    let blocks = lower_verb_body(verb, body_provider)?;
    let function = signature.into_function(entry, blocks);
    function.validate()?;
    Ok(function)
}

pub fn lower_verb_with_expressions(
    namespace: &str,
    verb: &VerbDecl,
    layouts: &impl BackendLayoutProvider,
    body_provider: &mut impl super::BackendExpressionProvider,
    entry: super::BackendBlockId,
) -> Result<BackendFunction, BackendContractError> {
    let signature = lower_verb_signature(namespace, verb, layouts)?;
    let blocks = lower_blocks(verb, body_provider)?;
    let function = signature.into_function(entry, blocks);
    function.validate()?;
    Ok(function)
}

pub(crate) fn lower_verb_with_expressions_as(
    symbol: SymbolIdentity,
    verb: &VerbDecl,
    layouts: &impl BackendLayoutProvider,
    body_provider: &mut impl super::BackendExpressionProvider,
    entry: super::BackendBlockId,
) -> Result<BackendFunction, BackendContractError> {
    let signature = lower_verb_signature_as(symbol, verb, layouts)?;
    let blocks = lower_blocks(verb, body_provider)?;
    let function = signature.into_function(entry, blocks);
    function.validate()?;
    Ok(function)
}

/// The blocks of `verb`, whose first block starts with the reads of its lent
/// parameters, so every value that the body uses is defined.
fn lower_blocks(
    verb: &VerbDecl,
    body_provider: &mut impl super::BackendExpressionProvider,
) -> Result<Vec<super::BackendBlock>, BackendContractError> {
    if let Some(reason) = body_provider.never_acts(verb) {
        let trap = super::BackendInstruction::Trap { reason, span: verb.span };
        let entry = super::BackendBlockId(0);
        let parameters = Vec::new();
        return Ok(vec![super::BackendBlock { id: entry, parameters, instructions: vec![trap] }]);
    }
    let mut blocks = super::lower_verb_body_with_expressions(verb, body_provider)?;
    if let Some(entry) = blocks.first_mut() {
        entry.instructions.splice(0..0, body_provider.entry_prologue());
    }
    Ok(blocks)
}

pub fn lower_verb_with_cleanup(
    namespace: &str,
    verb: &VerbDecl,
    layouts: &impl BackendLayoutProvider,
    body_provider: &impl BackendBodyProvider,
    entry: super::BackendBlockId,
    cleanup: Vec<super::BackendCleanupPlan>,
) -> Result<BackendFunction, BackendContractError> {
    let signature = lower_verb_signature(namespace, verb, layouts)?;
    let blocks = lower_verb_body(verb, body_provider)?;
    let function = signature.into_function_with_cleanup(entry, blocks, cleanup);
    function.validate()?;
    Ok(function)
}

pub fn lower_verb_signature(
    namespace: &str,
    verb: &VerbDecl,
    layouts: &impl BackendLayoutProvider,
) -> Result<BackendSignature, BackendContractError> {
    let symbol = SymbolIdentity::new(namespace, SymbolKind::Verb, &verb.name)
        .map_err(|error| unsupported(verb.span, error.to_string()))?;
    lower_verb_signature_as(symbol, verb, layouts)
}

fn lower_verb_signature_as(
    symbol: SymbolIdentity,
    verb: &VerbDecl,
    layouts: &impl BackendLayoutProvider,
) -> Result<BackendSignature, BackendContractError> {
    let parameters = verb
        .params
        .iter()
        .map(|parameter| lower_parameter(parameter, layouts))
        .collect::<Result<Vec<_>, _>>()?;
    let return_value = lower_return(verb.return_type.as_ref(), layouts)?;
    Ok(BackendSignature { symbol, parameters, return_value })
}

/// The parameter of the lowered verb for `parameter`. REQ-CG-0057: an instance keeps the parameter
/// of a type parameter that it gives `Void`, as a value without bytes.
pub(crate) fn lower_parameter(
    parameter: &Param,
    layouts: &(impl BackendLayoutProvider + ?Sized),
) -> Result<BackendParameter, BackendContractError> {
    if parameter.dispatch == crate::ast::DispatchMode::Dynamic {
        return Ok(BackendParameter {
            name: parameter.name.clone(),
            role: parameter.role.clone(),
            ty: BackendValueType::Pointer,
            passing: BackendPassingMode::Direct,
        });
    }
    let (ty, layout) = if parameter.ty.holds_nothing() {
        let layout = BackendLayout::EMPTY;
        (BackendValueType::Aggregate { layout }, Some(layout))
    } else {
        lower_type(&parameter.ty, layouts)?
    };
    let passing = if is_word_receiver(parameter, layouts) {
        BackendPassingMode::ExclusiveScalarLoan { ty }
    } else {
        passing_for(parameter.role.clone(), ty, layout, parameter.span)?
    };
    Ok(BackendParameter { name: parameter.name.clone(), role: parameter.role.clone(), ty, passing })
}

/// Whether the parameter is the observed receiver of a method and an enum that carries nothing.
/// Its value is one word, and a receiver is taken at its address, so that a dynamic object can
/// stand for it.
/// REQ-CG-0012
fn is_word_receiver(parameter: &Param, layouts: &(impl BackendLayoutProvider + ?Sized)) -> bool {
    parameter.name == "self"
        && parameter.role == Role::Abs
        && layouts.enum_layout_for(&parameter.ty).is_some_and(|layout| layout.is_tag())
}

/// How a verb hands its result to its caller.
/// REQ-CG-0043: a view of an aggregate (`-> abs T`) is the address of the place it observes.
pub(crate) fn lower_return(
    return_type: Option<&ReturnType>,
    layouts: &impl BackendLayoutProvider,
) -> Result<BackendReturn, BackendContractError> {
    let Some(return_type) = return_type else {
        return Ok(BackendReturn {
            role: None,
            ty: BackendValueType::Unit,
            passing: BackendReturnMode::Direct,
        });
    };
    if let Some(view) = view_return(return_type, layouts) {
        return Ok(view);
    }
    let (ty, layout) = lower_type(&return_type.ty, layouts)?;
    let aggregate =
        matches!(ty, BackendValueType::Aggregate { .. } | BackendValueType::Enum { .. });
    if return_type.access == ReturnAccess::Abs && aggregate {
        return Ok(BackendReturn { role: Some(Role::Abs), ty, passing: BackendReturnMode::View });
    }
    let passing = if is_runtime_storage(&return_type.ty) || is_one_address(&return_type.ty) {
        BackendReturnMode::Direct
    } else {
        layout.map_or(BackendReturnMode::Direct, |layout| BackendReturnMode::ReturnSlot { layout })
    };
    let role = Some(match return_type.access {
        ReturnAccess::Owned => Role::Erg,
        ReturnAccess::Abs => Role::Abs,
    });
    Ok(BackendReturn { role, ty, passing })
}

/// REQ-CG-0021: the header of a buffer view, the runtime's `ActusBuffer` (a data pointer, a
/// length and a capacity), is three words of the target's pointer width.
pub(crate) fn view_header_layout(
    layouts: &(impl BackendLayoutProvider + ?Sized),
) -> Option<BackendLayout> {
    let word = pointer_layout(layouts)?;
    Some(BackendLayout { size: word.size * 3, alignment: word.alignment })
}

/// The layout of an address, which a `Buffer` is.
pub(crate) fn pointer_layout(
    layouts: &(impl BackendLayoutProvider + ?Sized),
) -> Option<BackendLayout> {
    let span = crate::lexer::SourceSpan::new(0, 0);
    layouts.layout_for(&TypeName::builtin("Buffer", Vec::new(), None, span))
}

/// REQ-CG-0021: a verb that returns `-> abs Buffer` fills a header slot that its caller passes,
/// so a view needs neither an allocation nor a cleanup (ADR-0146). The callee copies the header
/// of the view it returns into the slot, the header of its `abs` parameter when it returns the
/// parameter unchanged, and the caller's value is the address of the slot.
fn view_return(
    return_type: &ReturnType,
    layouts: &impl BackendLayoutProvider,
) -> Option<BackendReturn> {
    if return_type.access != ReturnAccess::Abs || return_type.ty.name != "Buffer" {
        return None;
    }
    Some(BackendReturn {
        role: Some(Role::Abs),
        ty: BackendValueType::Pointer,
        passing: BackendReturnMode::ReturnSlot { layout: view_header_layout(layouts)? },
    })
}

/// Whether a value of the type is one address, which its binding, field or element holds: that of
/// the characters of a `String`, of device memory, of the descriptor of a `Region`, or of the block
/// of a box. A new value is another address, so a verb that lends such a participant with `ins` gets the place
/// that holds the address, like a scalar's, and every path carries what the call left there.
/// REQ-CG-0086, REQ-CG-0087, REQ-STD-0018
pub(crate) fn is_one_address(type_name: &TypeName) -> bool {
    ["String", "Region", "VolatileAddress", "VolatileWriteAddress"]
        .iter()
        .any(|name| type_name.is_language_type(name))
        || type_name.boxed_contents().is_some()
}

impl BackendPassingMode {
    /// The value of one word, a number or an address, that a loan of a participant of type `ty`
    /// lends the place of. The callee reads it there and leaves there what it makes of it.
    /// REQ-CG-0086, REQ-CG-0087
    pub(in crate::codegen) fn lent_word(&self, ty: BackendValueType) -> Option<BackendValueType> {
        match self {
            Self::ExclusiveScalarLoan { ty } => Some(*ty),
            // The place that is lent holds the address of the descriptor.
            Self::ExclusiveLoan { .. } if matches!(ty, BackendValueType::Region { .. }) => Some(ty),
            _ => None,
        }
    }
}

/// The type of a value of `type_name` in a signature, and the layout of its storage when the
/// signature names the storage instead of the value. A value that is one address goes over as
/// itself ([`is_one_address`]), and so does an `Option` of a view (REQ-CG-0032).
fn lower_type(
    type_name: &TypeName,
    layouts: &(impl BackendLayoutProvider + ?Sized),
) -> Result<(BackendValueType, Option<BackendLayout>), BackendContractError> {
    if type_name.name == "Region" {
        let layout = layouts.layout_for(type_name).ok_or_else(|| {
            unsupported(type_name.span, "no neutral layout is registered for `Region`")
        })?;
        return Ok((BackendValueType::Region { layout }, Some(layout)));
    }
    if is_runtime_storage(type_name) {
        return Ok((BackendValueType::Pointer, layouts.layout_for(type_name)));
    }
    if is_one_address(type_name) {
        return Ok((BackendValueType::Pointer, None));
    }
    let scalar = match type_name.name.as_str() {
        "Bool" => Some(BackendValueType::Bool),
        "Int" => Some(BackendValueType::Integer { signed: true, width: 32 }),
        "Usize" => Some(BackendValueType::Integer { signed: false, width: 64 }),
        _ => match crate::ast::primitive_type(&type_name.name) {
            Some(PrimitiveType::Integer { signed, width }) => {
                Some(BackendValueType::Integer { signed, width })
            }
            Some(PrimitiveType::Float { width }) => Some(BackendValueType::Float { width }),
            Some(PrimitiveType::Void) => Some(BackendValueType::Unit),
            None => None,
        },
    };
    if let Some(scalar) = scalar {
        return Ok((scalar, None));
    }
    if let Some(layout) = layouts.enum_layout_for(type_name) {
        if layout.niche_pointer {
            return Ok((BackendValueType::NichePointerOption { layout: layout.layout }, None));
        }
        if layout.is_tag() {
            return Ok((BackendValueType::Integer { signed: false, width: 32 }, None));
        }
        return Ok((BackendValueType::Enum { layout }, Some(layout.layout)));
    }
    let layout = layouts.layout_for(type_name).ok_or_else(|| {
        unsupported(
            type_name.span,
            format!("no neutral layout is registered for `{}`", type_name.name),
        )
    })?;
    let ty = BackendValueType::Aggregate { layout };
    Ok((ty, Some(layout)))
}

/// Whether a value of the type is the storage that the runtime keeps for it, named by its address:
/// a new value goes into that storage, and the address stays.
fn is_runtime_storage(type_name: &TypeName) -> bool {
    matches!(type_name.name.as_str(), "Arena" | "Buffer")
}

fn passing_for(
    role: Role,
    ty: BackendValueType,
    layout: Option<BackendLayout>,
    _span: crate::lexer::SourceSpan,
) -> Result<BackendPassingMode, BackendContractError> {
    match (role, layout) {
        (Role::Erg, Some(layout)) => Ok(BackendPassingMode::Indirect { layout }),
        (Role::Erg, None) | (Role::Abs, None) => Ok(BackendPassingMode::Direct),
        (Role::Abs, Some(layout)) => Ok(BackendPassingMode::Borrowed { layout }),
        (Role::Ins, Some(layout)) => Ok(BackendPassingMode::ExclusiveLoan { layout }),
        (Role::Dat, Some(layout)) => Ok(BackendPassingMode::OwnershipTransfer { layout }),
        (Role::Ins, None) => Ok(BackendPassingMode::ExclusiveScalarLoan { ty }),
        (Role::Dat, None) => Ok(BackendPassingMode::Direct),
    }
}

fn unsupported(span: crate::lexer::SourceSpan, reason: impl Into<String>) -> BackendContractError {
    BackendContractError::Unsupported(super::BackendUnsupportedOperation::new(
        "semantic-signature",
        span,
        BackendTargetContext {
            backend: "neutral-contract".to_owned(),
            target: "semantic-model".to_owned(),
        },
        reason,
    ))
}
