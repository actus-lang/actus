use std::path::{Path, PathBuf};

use crate::cli::terminal_output::{errln, outln};
use crate::configuration::publishable_manifest;
use crate::packages::identity::Version;
use crate::packages::registry::{DEFAULT_REGISTRY_URL, RegistryContext};
use crate::project::publication::{
    ProcessGates, PublishError, PublishReport, PublishRequest, publish_package,
};

use super::publish::RemoteOptions;

/// `actus publish --package <owner>/<name> [--to <registry>] --out <dir>`:
/// prepares the pull request to the registry's index and sends nothing
/// (ADR-0139 rule R11, ADR-0143 rule P2).
///
/// REQ-CLI-0019
pub(super) fn publish_to_registry(manifest: &Path, options: &RemoteOptions, out: PathBuf) -> i32 {
    match prepare(manifest, options, out) {
        Ok(report) => {
            print_report(&report);
            0
        }
        Err(message) => {
            errln!("error: {message}");
            1
        }
    }
}

/// Runs the gates and writes the publication to `out`.
pub(super) fn prepare(
    manifest: &Path,
    options: &RemoteOptions,
    out: PathBuf,
) -> Result<PublishReport, String> {
    let package = options.package.as_deref().unwrap_or_default();
    let parsed = publishable_manifest(manifest).map_err(|error| error.to_string())?;
    let registry_url = registry_url(options.to.as_deref(), &parsed.registries)?;
    let compiler = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|error| error.to_string())?;
    let context = RegistryContext::from_environment(options.offline);
    let gates = ProcessGates::new(
        std::env::current_exe().map_err(|error| format!("cannot find the compiler: {error}"))?,
    );
    let request = PublishRequest {
        manifest,
        package,
        registry_url: &registry_url,
        out: &out,
        compiler: &compiler,
        offline: options.offline,
        context: &context,
    };
    publish_package(&request, &gates).map_err(|error: PublishError| error.to_string())
}

/// The registry of `--to`: a base URL, or a name of the manifest's
/// `[registries]`; the default registry when `--to` is absent.
pub(super) fn registry_url(
    to: Option<&str>,
    registries: &std::collections::BTreeMap<String, String>,
) -> Result<String, String> {
    match to {
        None => Ok(DEFAULT_REGISTRY_URL.to_owned()),
        Some(url) if url.starts_with("https://") || url.starts_with("file://") => {
            Ok(url.to_owned())
        }
        Some(name) => registries.get(name).cloned().ok_or_else(|| {
            format!(
                "`--to {name}` is neither a base URL nor a name of `[registries]` in Actus.toml"
            )
        }),
    }
}

fn print_report(report: &PublishReport) {
    outln!("prepared {} {} for the index", report.package, report.version);
    outln!("archive checksum: {}", report.checksum);
    outln!("interface hash: {}", report.interface_hash);
    outln!("index line: {}", report.index_line);
    outln!("directory: {}", report.out.display());
    for file in [&report.index, &report.owner_names, &report.archive, &report.provenance] {
        outln!("  {}", file.display());
    }
    outln!("copy these files to the index repository and open a pull request");
}
