//! The verbs of a project, found by name.
//!
//! The lookup answers "what does this verb take and give back" from the
//! declarations of the validated module plan: the project's own verbs and the
//! verbs of the modules it imports, the standard library among them, with the
//! methods that their roles declare and their types perform. It reads
//! the parsed declarations; it analyzes nothing beyond what a check does.

use std::path::PathBuf;

use crate::ast::{
    DeclarationIdentity, ExternalVerbDecl, GenericParam, Param, PerformDecl, ReturnAccess,
    ReturnType, Role, RoleDecl, RoleMethod, TopLevelDecl, TypeName, VerbContract,
    VerbContractSectionKind, VerbDecl,
};
use crate::lexer::SourceSpan;
use crate::modules::aggregation::registry::ROOT_MODULE_PATH;
use crate::session::CompilationSession;

use super::facts::analyze_project;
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

/// A verb with the role that reaches it, when it is a method.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FoundVerb {
    pub(crate) signature: VerbSignature,
    /// The role whose method it is; `None` for a verb of a module.
    pub(crate) role: Option<String>,
    /// The type that performs it; `None` for a method as its role declares it.
    pub(crate) performer: Option<String>,
}

/// The parts the kinds of verb declaration share.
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
    /// The role of a method, and the type that performs it.
    role: Option<&'a str>,
    performer: Option<&'a TypeName>,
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
            role: None,
            performer: None,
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
            role: None,
            performer: None,
        }
    }

    /// The method as `role` declares it.
    fn of_role(role: &'a RoleDecl, method: &'a RoleMethod) -> Self {
        Self {
            name: &method.name,
            is_open: role.is_open,
            external: false,
            imported_alias: false,
            generic_parameters: &[],
            params: &method.params,
            return_type: method.return_type.as_ref(),
            doc: method.doc.as_ref(),
            contract: None,
            span: method.span,
            identity: role.identity,
            role: Some(&role.name),
            performer: None,
        }
    }

    /// The method that the target of `perform` performs.
    fn of_performance(perform: &'a PerformDecl, method: &'a VerbDecl) -> Self {
        Self {
            is_open: perform.is_open,
            imported_alias: perform.module_import,
            role: Some(&perform.role_name),
            performer: Some(&perform.target),
            ..Self::of_verb(method)
        }
    }

    /// The verbs and the methods that `declaration` declares.
    /// REQ-DIAG-0036
    fn declared_by(declaration: &'a TopLevelDecl) -> Vec<Self> {
        match declaration {
            TopLevelDecl::Verb(verb) => vec![Self::of_verb(verb)],
            TopLevelDecl::ExternalVerb(verb) => vec![Self::of_external(verb)],
            TopLevelDecl::Role(role) => {
                role.methods.iter().map(|method| Self::of_role(role, method)).collect()
            }
            TopLevelDecl::Perform(perform) => {
                let methods = perform.methods.iter();
                methods.map(|method| Self::of_performance(perform, method)).collect()
            }
            _ => Vec::new(),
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
) -> Result<Vec<FoundVerb>, CheckOutcome> {
    let analyzed = analyze_project(request.input.as_deref(), &request.policy, &request.overlays)?;
    let mut found: Vec<(usize, FoundVerb)> = Vec::new();
    for program in &analyzed.plan.programs {
        let home = (program.package.as_str(), program.module_path.as_str());
        for parts in program.targeted.declarations.iter().flat_map(VerbParts::declared_by) {
            // An imported verb appears in its importer as an alias; its own
            // unit has the declaration.
            if parts.imported_alias {
                continue;
            }
            let Some(signature) = signature_of(&parts, home, &analyzed.project.session) else {
                continue;
            };
            // A program holds a copy of a role that it knows; its own unit has the declaration.
            let is_copy =
                parts.role.is_some() && declaring_module(&parts, home) != own_module(home);
            if is_copy {
                continue;
            }
            let key = parts.span.start;
            let role = parts.role.map(|role| role.rsplit("::").next().unwrap_or(role).to_owned());
            let matches = match &role {
                Some(role) => method_matches(&request.name, role, &signature),
                None => name_matches(&request.name, &signature),
            };
            if matches && !found.iter().any(|(known, _)| *known == key) {
                let performer = parts.performer.map(TypeName::to_string);
                found.push((key, FoundVerb { signature, role, performer }));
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

/// Whether `query` names the method `signature` of `role`, whose name has the role before it.
fn method_matches(query: &str, role: &str, signature: &VerbSignature) -> bool {
    let name = format!("{role}::{}", signature.name);
    name_matches(query, &VerbSignature { name, ..signature.clone() })
}

/// The signature that `parts` writes; `home` is the package and the module path of its program.
fn signature_of(
    parts: &VerbParts<'_>,
    home: (&str, &str),
    session: &CompilationSession,
) -> Option<VerbSignature> {
    let (path, line, column) = {
        let map = session.source_map().lock();
        let (path, start, source) = map.file_containing(parts.span.start)?;
        let (line, column) =
            crate::diagnostics::line_column(source, parts.span.start.saturating_sub(start));
        (path.to_path_buf(), line, column)
    };
    let (package, module) = declaring_module(parts, home);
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
/// identity; those of its program, `home`, for a method that a type performs, and
/// empty for another verb without one.
fn declaring_module(parts: &VerbParts<'_>, home: (&str, &str)) -> (String, String) {
    let (package, module) = match parts.identity.map(|identity| identity.identity()) {
        Some(DeclarationIdentity::Declaration(path)) => (path.package(), path.module_path()),
        _ if parts.performer.is_some() => home,
        _ => ("", ""),
    };
    own_module((package, module))
}

/// The package and the module path of a program as an answer shows them: the root module of a
/// package has the empty module path.
fn own_module((package, module): (&str, &str)) -> (String, String) {
    let module = if module == ROOT_MODULE_PATH { "" } else { module };
    (package.to_owned(), module.to_owned())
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
