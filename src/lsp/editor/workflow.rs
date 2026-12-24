use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use super::cancellation::CancellationToken;
use super::documents::DocumentStore;
use super::protocol::{LspDiagnostic, ResponseMetadata};
use super::uri::file_uri_to_path;
use crate::configuration::CompilerConfiguration;
use crate::configuration::LoadPolicy;
use crate::scratch::{ScratchDirectory, end_line, output_unless, status_of};
use crate::target::TargetSpec;

pub(in crate::lsp) fn run(
    params: &Value,
    store: &DocumentStore,
    target: &TargetSpec,
    metadata: &mut ResponseMetadata,
    cancellation: Option<&CancellationToken>,
) -> Value {
    let Some((uri, version)) = request_document(params) else {
        metadata.result_state = "invalid";
        return result("invalid", "", "missing textDocument URI or version", None, Vec::new());
    };
    let Some(document) = store.get(uri) else {
        metadata.result_state = "unsupported";
        return result("unsupported", "", "document is not open", None, Vec::new());
    };
    if document.version != version {
        metadata.result_state = "stale";
        return result("stale", "", "document version is stale", None, Vec::new());
    }
    let Some(path) = validated_path(uri) else {
        metadata.result_state = "unsupported";
        return result("unsupported", "", "workflow requires a local file URI", None, Vec::new());
    };
    if cancellation.is_some_and(CancellationToken::is_canceled) {
        metadata.result_state = "partial";
        return result("canceled", "", "workflow canceled before execution", None, Vec::new());
    }
    if let Some(response) = validate_source(uri, &path, &document.text, store, target, metadata) {
        return response;
    }
    execute(path, uri, version, cancellation, metadata)
}

fn request_document(params: &Value) -> Option<(&str, i64)> {
    let document = params.get("textDocument")?;
    Some((document.get("uri")?.as_str()?, document.get("version")?.as_i64()?))
}

fn validated_path(uri: &str) -> Option<std::path::PathBuf> {
    let path = file_uri_to_path(uri)?;
    (path.extension().and_then(|extension| extension.to_str()) == Some("act") && path.is_file())
        .then_some(path)
}

fn validate_source(
    uri: &str,
    path: &Path,
    source: &str,
    store: &DocumentStore,
    target: &TargetSpec,
    metadata: &mut ResponseMetadata,
) -> Option<Value> {
    if let Err(message) = saved_source_status(path, source) {
        metadata.result_state = "unsupported";
        return Some(result("unsupported", "", &message, None, Vec::new()));
    }
    if let Err(message) = target_status(path, target, store.load_policy()) {
        metadata.result_state = "unsupported";
        return Some(result("unsupported", "", &message, None, Vec::new()));
    }
    let diagnostics = super::diagnostics::analyze_document_for_target(
        uri,
        source,
        &store.source_overlays(),
        target,
    );
    if !diagnostics.is_empty() {
        metadata.result_state = "invalid";
        return Some(result("invalid", "", "source validation failed", None, diagnostics));
    }
    None
}

fn saved_source_status(path: &Path, source: &str) -> Result<(), String> {
    let disk_source =
        fs::read_to_string(path).map_err(|error| format!("cannot read source: {error}"))?;
    if disk_source != source {
        return Err("unsaved source must be saved before running".to_owned());
    }
    Ok(())
}

fn target_status(path: &Path, target: &TargetSpec, policy: &LoadPolicy) -> Result<(), String> {
    let configuration = CompilerConfiguration::from_input_path_with_lockfile_policy(path, policy)
        .map_err(|error| error.to_string())?;
    if configuration.target().triple() != target.triple() {
        return Err("document target differs from the active LSP target".to_owned());
    }
    Ok(())
}

/// Builds the program at `path` into a directory of the server and starts it from there, so a
/// canceled run ends the program itself.
///
/// REQ-CLI-0035
fn execute(
    path: std::path::PathBuf,
    uri: &str,
    version: i64,
    cancellation: Option<&CancellationToken>,
    metadata: &mut ResponseMetadata,
) -> Value {
    let is_canceled = || cancellation.is_some_and(CancellationToken::is_canceled);
    match build_and_start(&path, is_canceled) {
        Ok(Some(ended)) => {
            let state = if ended.exit_code == Some(0) { "completed" } else { "failed" };
            json!({"status":state,"uri":uri,"version":version,"stdout":ended.stdout,"stderr":ended.stderr,"exitCode":ended.exit_code,"diagnostics":[]})
        }
        Ok(None) => {
            metadata.result_state = "partial";
            result("canceled", "", "workflow canceled", None, Vec::new())
        }
        Err(message) => failed(metadata, message),
    }
}

/// How a run ended: the program, or the build when that failed.
struct EndedRun {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// `None` when the run was canceled.
fn build_and_start(
    path: &Path,
    is_canceled: impl Fn() -> bool,
) -> Result<Option<EndedRun>, String> {
    let scratch = ScratchDirectory::new("actus-run").map_err(|error| error.to_string())?;
    let program = scratch.join("program");
    let compiler = std::env::current_exe()
        .map_err(|error| format!("cannot locate actus executable: {error}"))?;
    let mut build = Command::new(compiler);
    build.args(["build", "--emit", "exe", "-o"]).arg(&program).arg(path);
    let built = output_unless(&mut build, &is_canceled)
        .map_err(|error| format!("cannot start workflow: {error}"))?;
    let Some(built) = built else { return Ok(None) };
    if !built.status.success() {
        return Ok(Some(EndedRun {
            exit_code: built.status.code(),
            stdout: String::new(),
            stderr: text(&built.stderr),
        }));
    }
    let ended = output_unless(&mut Command::new(&program), &is_canceled)
        .map_err(|error| format!("cannot start workflow: {error}"))?;
    Ok(ended.map(|ended| {
        let exit_code = status_of(ended.status);
        // The last line is the one that `actus run` writes.
        let stderr = format!("{}{}\n", text(&ended.stderr), end_line(ended.status));
        EndedRun { exit_code: Some(exit_code), stdout: text(&ended.stdout), stderr }
    }))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn failed(metadata: &mut ResponseMetadata, message: String) -> Value {
    metadata.result_state = "invalid";
    result("failed", "", &message, None, Vec::new())
}

fn result(
    status: &str,
    stdout: &str,
    stderr: &str,
    exit_code: Option<i32>,
    diagnostics: Vec<LspDiagnostic>,
) -> Value {
    json!({"status":status,"stdout":stdout,"stderr":stderr,"exitCode":exit_code,"diagnostics":diagnostics})
}
