pub(super) mod code_lens;
pub(super) mod completion;
pub(super) mod completion_members;
pub(super) mod completion_scope;
// The index is built by the package analysis; the editor features use it from step 5.3 of
// ADR-0141 on.
#[cfg_attr(not(test), expect(dead_code, unused_imports, reason = "used from 5.3"))]
pub(super) mod declaration_index;
pub(super) mod definition;
pub(super) mod diagnostics;
pub(super) mod formatting;
pub(super) mod hover;
pub(super) mod navigation;
pub(super) mod package_analysis;
pub(super) mod package_failure;
pub(super) mod quick_fixes;
pub(super) mod rename;
pub(super) mod sibling_declarations;
pub(super) mod signature_help;
pub(super) mod workflow;

use super::protocol::{self, cancellation, server};
use super::queries::cache as query_cache;
use super::workspace::{documents, module_scope, position, uri};
