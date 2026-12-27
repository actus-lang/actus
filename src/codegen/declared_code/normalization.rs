use crate::ast::Program;
use crate::codegen::{constants, serialization};

/// Writes into `program` the code that its declarations stand for: the verbs of its serialization
/// contracts, the steps of its statements and the values of its constants. The analysis and the
/// lowering read the same program.
/// REQ-CG-0015, REQ-TYPE-0079
pub(crate) fn normalize_program(program: &Program) -> Program {
    let mut normalized = program.clone();
    serialization::append_builtin_serialization_error(&mut normalized);
    super::frame_validators::append_generated_serialization_validators(&mut normalized);
    serialization::append_generated_serialization_encoders(&mut normalized);
    serialization::append_generated_serialization_decoders(&mut normalized);
    serialization::append_generated_serialization_migrations(&mut normalized);
    normalized.assert_node_identities("after the serialization verbs are generated");
    let mut normalized = crate::semantic::normalize_generated_locals(&normalized);
    constants::inline_constants(&mut normalized);
    normalized.assert_node_identities("after the normalization for code generation");
    normalized
}
