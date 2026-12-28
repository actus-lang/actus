//! Signature help of a call that names the method of a role.

use serde_json::Value;

use crate::lexer::scan;
use crate::parser::parse;
use crate::project::check::OpenSources;

use super::lookup::{CallContext, callable_signature};
use crate::lsp::editor::definition::{
    MethodSite, PackageKnowledge, ParsedText, calls_performer, possible_methods, recorded_method,
};
use crate::lsp::editor::uri::file_uri_to_path;

/// The methods that a call shows.
pub(super) enum MethodSignatures {
    /// The method that the analysis recorded as the callee of the call.
    Recorded(Value),
    /// Each method that a call without a record can name; none when the record names a verb.
    Possible(Vec<Value>),
}

/// The signatures of the methods that `call` in the document `uri` names or can name.
///
/// REQ-DIAG-0036, REQ-DIAG-0037
pub(super) fn method_signatures(
    uri: &str,
    source: &str,
    call: &CallContext,
    overlays: &OpenSources,
    knowledge: &PackageKnowledge,
) -> MethodSignatures {
    let none = || MethodSignatures::Possible(Vec::new());
    let Some(path) = file_uri_to_path(uri) else { return none() };
    let index = knowledge.current.as_ref().and_then(|analysis| analysis.declarations());
    if let Some(index) = index
        && let Some(named) = index.use_at(&path, call.span.end)
        && let Some(entry) = index.entry(named)
    {
        let method = named.method().and_then(|_| recorded_method(entry, overlays));
        return method.map_or_else(none, |site| MethodSignatures::Recorded(signature_of(&site)));
    }
    let tokens = scan(source).0;
    if !call.is_empty && !calls_performer(&tokens, call.span.end) {
        return none();
    }
    let Ok(program) = parse(tokens) else { return none() };
    let text = ParsedText { path: &path, uri, source, program: &program };
    let sites = possible_methods(&text, &call.callee, overlays, knowledge.analysis.as_deref());
    MethodSignatures::Possible(sites.iter().map(signature_of).collect())
}

/// The signature of a method: its label is the form of the call, and its documentation begins with
/// the role or the performance that holds it.
fn signature_of(site: &MethodSite) -> Value {
    let holder = format!("`{}`", site.holder);
    let documentation = match site.documentation.as_deref().filter(|text| !text.is_empty()) {
        Some(documentation) => format!("{holder}\n\n{documentation}"),
        None => holder,
    };
    callable_signature(
        &site.name,
        &[],
        &site.params,
        site.return_type.as_ref(),
        Some(&documentation),
    )
}
