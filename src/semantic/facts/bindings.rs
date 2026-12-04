use crate::ast::{PrimitiveType, Role, primitive_type};
use crate::lexer::SourceSpan;
use crate::semantic::{AccessState, OwnershipEvent, OwnershipState, PlaceState, SemanticModel};

use super::type_label::type_label;

/// Prefix of the locals the compiler synthesizes; they are not user bindings.
const GENERATED_BINDING_PREFIX: &str = "__actus_generated_";

/// What an out-of-range index does at run time for every indexed type.
pub(super) const OUT_OF_BOUNDS_BEHAVIOR: &str = "deterministic runtime trap";

/// One user-visible binding with its final ownership and access state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingFact {
    /// Position of the binding in the analyzer's binding table.
    pub index: usize,
    pub name: String,
    pub role: Role,
    /// The type as printed to users; `inferred` when the analyzer has none.
    pub type_name: String,
    pub ownership: OwnershipState,
    pub access: AccessState,
    /// The events that changed the state of the binding, in the order the
    /// analysis recorded them (ADR-0128). `ownership` and `access` are the
    /// state after the last of them.
    pub history: Vec<OwnershipEvent>,
    /// Whether the declared type is a scalar type, a value that has no
    /// ownership state (ADR-0126). A client reads this instead of inferring
    /// it from the spelling of `type_name`.
    pub scalar: bool,
    pub span: SourceSpan,
    /// Present when the type supports checked indexing.
    pub indexed: Option<IndexedTypeFact>,
}

impl BindingFact {
    /// The state of the binding at the byte `position` of the file the
    /// facts belong to, and the event that put it there (ADR-0128).
    pub fn state_at(&self, position: usize) -> PlaceState<'_> {
        crate::semantic::state_at(&self.history, position)
    }
}

/// Checked-indexing contract of a `Buffer` or `Array[T, N]` binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndexedTypeFact {
    pub element_type: String,
    /// The array capacity as spelled in the type; `None` for a buffer.
    pub capacity: Option<String>,
    /// The valid index range, for example `0 <= index < 4`.
    pub bounds: String,
    pub out_of_bounds: &'static str,
}

/// Collects the bindings of `model`, leaving out compiler-generated locals.
pub(super) fn binding_facts(model: &SemanticModel) -> Vec<BindingFact> {
    model
        .bindings
        .iter()
        .enumerate()
        .filter(|(_, binding)| !binding.name.starts_with(GENERATED_BINDING_PREFIX))
        .map(|(index, binding)| {
            let type_name = model
                .binding_type_names
                .get(&index)
                .map(type_label)
                .or_else(|| binding.ty.map(|ty| ty.spec().name.to_owned()))
                .unwrap_or_else(|| "inferred".to_owned());
            BindingFact {
                index,
                name: binding.name.clone(),
                role: binding.role.clone(),
                indexed: indexed_type_fact(&type_name),
                scalar: is_scalar_type_name(&type_name),
                type_name,
                ownership: binding.ownership.clone(),
                access: binding.access.clone(),
                history: model.history.events(index).to_vec(),
                span: binding.span,
            }
        })
        .collect()
}

/// REQ-COPY-0017: the scalar types are `Int`, `Bool`, `Usize`, the fixed-width
/// integers, and the floats; every one of them is a value without ownership state.
/// REQ-COPY-0027: a binding fact says whether its declared type is a scalar.
fn is_scalar_type_name(type_name: &str) -> bool {
    matches!(type_name, "Int" | "Bool")
        || primitive_type(type_name)
            .is_some_and(|primitive| !matches!(primitive, PrimitiveType::Void))
}

fn indexed_type_fact(type_name: &str) -> Option<IndexedTypeFact> {
    if type_name == "Buffer" {
        return Some(IndexedTypeFact {
            element_type: "u8".to_owned(),
            capacity: None,
            bounds: "0 <= index < length".to_owned(),
            out_of_bounds: OUT_OF_BOUNDS_BEHAVIOR,
        });
    }
    let arguments =
        type_name.strip_prefix("Array[")?.strip_suffix(']')?.split(", ").collect::<Vec<_>>();
    (arguments.len() == 2).then(|| IndexedTypeFact {
        element_type: arguments[0].to_owned(),
        capacity: Some(arguments[1].to_owned()),
        bounds: format!("0 <= index < {}", arguments[1]),
        out_of_bounds: OUT_OF_BOUNDS_BEHAVIOR,
    })
}
