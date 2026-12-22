//! The `package_add` tool: the one tool of the server that writes (ADR-0144
//! rule S9). It does what `actus add` does, after the agent has named the
//! effects of the version that will be added.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::configuration::{
    ActusLock, AddRequest, LockedRegistryPackage, add_dependency, manifest_path_in_directory,
};
use crate::mcp::protocol::RpcError;
use crate::packages::identity::PackageName;
use crate::packages::registry::{
    DEFAULT_REGISTRY_URL, IndexEntry, IndexError, IndexSource, ReaderIndexSource,
};

use crate::mcp::tools::arguments::Arguments;
use crate::mcp::tools::outcome::ToolOutcome;
use crate::mcp::tools::schema::{object, project_path_property, tool_description};
use crate::mcp::tools::tool_context::ToolContext;

pub(in crate::mcp::tools) const NAME: &str = "package_add";

const DESCRIPTION: &str = "Add one registry dependency to the Actus.toml of the project and lock it, exactly as `actus add <name>[@<requirement>]` does. This is the one tool of the server that writes: it changes Actus.toml and Actus.lock, so the person must confirm each call. `accept_effects` must list, by name, every effect of the version that will be locked (an empty list for a version with none); when it differs from the effects of that version nothing is written and the error result names the effects of that version. Read them with `package_info` first and show them to the person. It never removes, upgrades or replaces a dependency, never selects a yanked version, and refuses a key the manifest already uses; when the lock fails, Actus.toml is as it was. It reads the registry over the network.";

pub(in crate::mcp::tools) fn descriptor() -> Value {
    let mut description = tool_description(
        NAME,
        "Add a package to the project",
        DESCRIPTION,
        object(
            &json!({
                "name": { "type": "string", "description": "The package, `<owner>/<name>`." },
                "requirement": { "type": "string", "description": "A version requirement as in `actus add <name>@<requirement>`. Default: `^` and the newest version that is not yanked." },
                "accept_effects": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "The effects of the version that will be added, by name; the call is refused unless they are exactly the effects of that version.",
                },
                "path": project_path_property("The project directory, relative to the server root. Default: the root, which must be a project."),
            }),
            &["name", "accept_effects"],
        ),
        object(
            &json!({
                "line": { "type": "string", "description": "The line written to the `[dependencies]` table of Actus.toml." },
                "package": { "type": "string" },
                "version": { "type": "string", "description": "The version Actus.lock now holds." },
                "checksum": { "type": "string", "description": "The `sha256` of the archive, as locked." },
                "effects": { "type": "array", "items": { "type": "string" } },
            }),
            &["line", "package", "version", "checksum", "effects"],
        ),
    );
    description["annotations"] = json!({
        "title": "Add a package to the project",
        "readOnlyHint": false,
        "destructiveHint": false,
        "idempotentHint": false,
        "openWorldHint": true,
    });
    description
}

/// Reads the index of the registry the server's catalog comes from where the
/// manifest says the default registry, so the tool adds from the registry
/// whose effects the agent read.
struct ServerRegistry<'a> {
    url: &'a str,
}

impl IndexSource for ServerRegistry<'_> {
    fn versions(
        &self,
        registry_url: &str,
        package: &PackageName,
    ) -> Result<Vec<IndexEntry>, IndexError> {
        let url = if registry_url == DEFAULT_REGISTRY_URL { self.url } else { registry_url };
        ReaderIndexSource.versions(url, package)
    }
}

/// The files `package_add` may change, as they were before the call.
struct Snapshot {
    manifest: String,
    lock: Option<Vec<u8>>,
}

impl Snapshot {
    fn take(manifest: &Path) -> Result<Self, String> {
        Ok(Self {
            manifest: fs::read_to_string(manifest)
                .map_err(|error| format!("cannot read the manifest: {error}"))?,
            lock: fs::read(manifest.with_file_name("Actus.lock")).ok(),
        })
    }

    fn restore(&self, manifest: &Path) {
        let lock = manifest.with_file_name("Actus.lock");
        let _ = fs::write(manifest, &self.manifest);
        let _ = match &self.lock {
            Some(bytes) => fs::write(&lock, bytes),
            None => fs::remove_file(&lock),
        };
    }
}

/// Adds the dependency and answers the line, the version and the checksum.
/// The effects of the version that `actus add` locked are compared with
/// `accept_effects` after the add, and a difference restores both files.
///
/// REQ-CLI-0030
pub(in crate::mcp::tools) fn call(
    context: &ToolContext,
    arguments: &Value,
) -> Result<ToolOutcome, RpcError> {
    let arguments = Arguments::read(arguments, &["name", "requirement", "accept_effects", "path"])?;
    let request = AddRequest {
        package: arguments.required_string("name")?.to_owned(),
        requirement: arguments.optional_string("requirement")?.map(str::to_owned),
        local_name: None,
        registry: None,
    };
    let accepted = accepted_effects(&arguments)?;
    let path = arguments.optional_string("path")?.unwrap_or(".");
    Ok(add(context, path, &request, &accepted).unwrap_or_else(ToolOutcome::failure))
}

/// The `accept_effects` argument as a set of names.
fn accepted_effects(arguments: &Arguments<'_>) -> Result<BTreeSet<String>, RpcError> {
    let invalid = || RpcError::invalid_params("`accept_effects` must be an array of effect names");
    let list =
        arguments.get("accept_effects").ok_or_else(invalid)?.as_array().ok_or_else(invalid)?;
    list.iter().map(|effect| effect.as_str().map(str::to_owned).ok_or_else(invalid)).collect()
}

fn add(
    context: &ToolContext,
    path: &str,
    request: &AddRequest,
    accepted: &BTreeSet<String>,
) -> Result<ToolOutcome, String> {
    let directory = context.confinement.existing(path).map_err(|refusal| refusal.0)?;
    let manifest = manifest_path_in_directory(&directory)
        .ok_or_else(|| format!("`{path}` is not a project directory: it has no Actus.toml"))?;
    let snapshot = Snapshot::take(&manifest)?;
    let source = ServerRegistry { url: &context.catalog_registry };
    let report = add_dependency(&manifest, request, &source)
        .map_err(|error| error.report(&manifest.with_file_name("Actus.lock")))?;
    let locked = locked_package(&manifest, &request.package).inspect_err(|_| {
        snapshot.restore(&manifest);
    })?;
    let actual: BTreeSet<String> = locked.effects.iter().cloned().collect();
    if &actual != accepted {
        snapshot.restore(&manifest);
        return Err(format!(
            "`{}` {} performs [{}], not the accepted [{}]: nothing was written; show the effects to the person and call again with them",
            locked.package,
            locked.version,
            actual.iter().cloned().collect::<Vec<_>>().join(", "),
            accepted.iter().cloned().collect::<Vec<_>>().join(", "),
        ));
    }
    Ok(ToolOutcome::answer(json!({
        "line": report.line,
        "package": locked.package,
        "version": locked.version,
        "checksum": locked.checksum,
        "effects": locked.effects,
    })))
}

/// The entry of `package` in the lockfile next to `manifest`.
fn locked_package(manifest: &Path, package: &str) -> Result<LockedRegistryPackage, String> {
    let text = fs::read_to_string(manifest.with_file_name("Actus.lock"))
        .map_err(|error| format!("cannot read Actus.lock after locking: {error}"))?;
    let lock = ActusLock::parse(&text).map_err(|error| error.to_string())?;
    lock.registry_packages
        .into_iter()
        .find(|locked| locked.package == package)
        .ok_or_else(|| format!("Actus.lock holds no entry for `{package}` after locking"))
}
