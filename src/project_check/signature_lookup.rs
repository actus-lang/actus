//! The verbs of a project, found by name.
//!
//! The lookup answers "what does this verb take and give back" from the
//! declarations of the validated module plan: the project's own verbs and the
//! verbs of the modules it imports, the standard library among them. It reads
//! the parsed declarations; it analyzes nothing beyond what a check does.

use std::path::PathBuf;

use crate::ast::{
    DeclarationIdentity, ExternalVerbDecl, GenericParam, Param, ReturnAccess, ReturnType, Role,
    TopLevelDecl, VerbContract, VerbContractSectionKind, VerbDecl,
};
use crate::lexer::SourceSpan;
use crate::modules::aggregation::registry::ROOT_MODULE_PATH;
use crate::session::CompilationSession;

use super::project_facts::analyze_project;
use super::request::{CheckOutcome, SourceOverlay};
use crate::configuration::LoadPolicy;

/// What to look up. Like a check, it reads the project from disk except for
/// the files named by `overlays`, and writes nothing.
#[derive(Debug)]
pub(crate) struct SignatureRequest {
    /// The file or project directory; `None` is the project of the current
    /// directory.
    pub(crate) input: Option<String>,
    pub(crate) overlays: Vec<SourceOverlay>,
    pub(crate) policy: LoadPolicy,
    /// A verb name, alone (`area`) or qualified by the tail of its module path
    /// (`geometry::area`, `std::io::read_line`).
    pub(crate) name: String,
}

/// One parameter of a verb.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ParameterSignature {
    pub(crate) name: String,
    pub(crate) role: Role,
    /// The type as written, such as `Buffer` or `Result[Int, IoError]`.
    pub(crate) type_name: String,
}

/// One section of a verb's contract block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ContractText {
    /// The section name, such as `purpose` or `errors`.
    pub(crate) section: &'static str,
    pub(crate) text: String,
}

/// A verb found by [`run_project_signatures`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VerbSignature {
    pub(crate) name: String,
    /// The package that declares the verb.
    pub(crate) package: String,
    /// The module path that declares the verb, as an importer writes it
    /// (`geometry`, `std::io`); empty for the root module of the package.
    pub(crate) module: String,
    /// Whether the verb is `open`, which makes it part of its module's
    /// public face.
    pub(crate) open: bool,
    /// Whether the verb is declared `extern` and implemented by the runtime.
    pub(crate) external: bool,
    pub(crate) generic_parameters: Vec<String>,
    pub(crate) parameters: Vec<ParameterSignature>,
    /// The return type as written, with `abs` in front of a returned view;
    /// `None` when the verb returns nothing.
    pub(crate) returns: Option<String>,
    /// The `"""` documentation block.
    pub(crate) documentation: Option<String>,
    pub(crate) contract: Vec<ContractText>,
    /// The file the verb is declared in and the 1-based line and character
    /// column where the declaration starts.
    pub(crate) path: PathBuf,
    pub(crate) line: usize,
    pub(crate) column: usize,
}

/// The parts the two kinds of verb declaration share.
struct VerbParts<'a> {
    name: &'a str,
    is_open: bool,
    external: bool,
    imported_alias: bool,
    generic_parameters: &'a [GenericParam],
    params: &'a [Param],
    return_type: Option<&'a ReturnType>,
    doc: Option<&'a String>,
    contract: Option<&'a VerbContract>,
    span: SourceSpan,
    identity: Option<crate::ast::DeclarationId>,
}

impl<'a> VerbParts<'a> {
    fn of_verb(verb: &'a VerbDecl) -> Self {
        Self {
            name: &verb.name,
            is_open: verb.is_open,
            external: false,
            imported_alias: false,
            generic_parameters: &verb.generic_parameters,
            params: &verb.params,
            return_type: verb.return_type.as_ref(),
            doc: verb.doc.as_ref(),
            contract: verb.contract.as_ref(),
            span: verb.span,
            identity: verb.identity,
        }
    }

    fn of_external(verb: &'a ExternalVerbDecl) -> Self {
        Self {
            name: &verb.name,
            is_open: verb.is_open,
            external: verb.intrinsic().is_none(),
            imported_alias: verb.module_import,
            generic_parameters: &verb.generic_parameters,
            params: &verb.params,
            return_type: verb.return_type.as_ref(),
            doc: verb.doc.as_ref(),
            contract: verb.contract.as_ref(),
            span: verb.span,
            identity: verb.identity,
        }
    }
}

/// Loads the project of `request` exactly as a check does and returns the
/// verbs whose name matches `request.name`, in the order the plan lists them
/// (the caller first, then the imported units), each declaration once. A
/// project that cannot be loaded or analyzed gives the outcome a check would
/// report.
pub(crate) fn run_project_signatures(
    request: &SignatureRequest,
) -> Result<Vec<VerbSignature>, CheckOutcome> {
    let analyzed = analyze_project(request.input.as_deref(), &request.policy, &request.overlays)?;
    let mut found: Vec<(usize, VerbSignature)> = Vec::new();
    for program in &analyzed.plan.programs {
        for declaration in &program.targeted.declarations {
            let parts = match declaration {
                TopLevelDecl::Verb(verb) => VerbParts::of_verb(verb),
                TopLevelDecl::ExternalVerb(verb) => VerbParts::of_external(verb),
                _ => continue,
            };
            // An imported verb appears in its importer as an alias; its own
            // unit has the declaration.
            if parts.imported_alias {
                continue;
            }
            let Some(signature) = signature_of(&parts, &analyzed.project.session) else {
                continue;
            };
            let key = parts.span.start;
            let matches = name_matches(&request.name, &signature);
            if matches && !found.iter().any(|(known, _)| *known == key) {
                found.push((key, signature));
            }
        }
    }
    Ok(found.into_iter().map(|(_, signature)| signature).collect())
}

/// Whether `query` names `signature`: the whole `package::module::name`, or a
/// tail of it that starts at a `::` boundary.
pub(super) fn name_matches(query: &str, signature: &VerbSignature) -> bool {
    let mut segments = vec![signature.package.as_str()];
    if !signature.module.is_empty() {
        segments.push(&signature.module);
    }
    segments.push(&signature.name);
    let full = segments.join("::");
    full == query || full.ends_with(&format!("::{query}"))
}

fn signature_of(parts: &VerbParts<'_>, session: &CompilationSession) -> Option<VerbSignature> {
    let (path, line, column) = {
        let map = session.source_map().lock();
        let (path, start, source) = map.file_containing(parts.span.start)?;
        let (line, column) =
            crate::diagnostics::line_column(source, parts.span.start.saturating_sub(start));
        (path.to_path_buf(), line, column)
    };
    let (package, module) = declaring_module(parts);
    Some(VerbSignature {
        name: parts.name.to_owned(),
        package,
        module,
        open: parts.is_open,
        external: parts.external,
        generic_parameters: parts.generic_parameters.iter().map(|g| g.name.clone()).collect(),
        parameters: parts.params.iter().map(parameter_signature).collect(),
        returns: parts.return_type.map(return_label),
        documentation: parts.doc.cloned(),
        contract: parts.contract.map(contract_texts).unwrap_or_default(),
        path,
        line,
        column,
    })
}

/// The package and the module path of the verb, from its declaration
/// identity; both are empty for a verb without one. The root module of a
/// package has the empty module path.
fn declaring_module(parts: &VerbParts<'_>) -> (String, String) {
    match parts.identity.map(|identity| identity.identity()) {
        Some(DeclarationIdentity::Declaration(path)) => {
            let module = match path.module_path() {
                ROOT_MODULE_PATH => "",
                module => module,
            };
            (path.package().to_owned(), module.to_owned())
        }
        _ => (String::new(), String::new()),
    }
}

fn parameter_signature(parameter: &Param) -> ParameterSignature {
    ParameterSignature {
        name: parameter.name.clone(),
        role: parameter.role.clone(),
        type_name: parameter.ty.to_string(),
    }
}

fn return_label(return_type: &ReturnType) -> String {
    match return_type.access {
        ReturnAccess::Owned => return_type.ty.to_string(),
        ReturnAccess::Abs => format!("abs {}", return_type.ty),
    }
}

fn contract_texts(contract: &VerbContract) -> Vec<ContractText> {
    contract
        .sections
        .iter()
        .map(|section| ContractText {
            section: section_label(section.kind),
            text: section.text.clone(),
        })
        .collect()
}

const fn section_label(kind: VerbContractSectionKind) -> &'static str {
    match kind {
        VerbContractSectionKind::Purpose => "purpose",
        VerbContractSectionKind::Inputs => "inputs",
        VerbContractSectionKind::Outputs => "outputs",
        VerbContractSectionKind::Ownership => "ownership",
        VerbContractSectionKind::Invariants => "invariants",
        VerbContractSectionKind::Errors => "errors",
        VerbContractSectionKind::SideEffects => "side_effects",
        VerbContractSectionKind::Abi => "abi",
    }
}
