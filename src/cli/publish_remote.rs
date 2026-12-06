use std::path::{Path, PathBuf};

use crate::cli::terminal_output::{errln, outln};
use crate::configuration::publishable_manifest;
use crate::package_identity::Version;
use crate::publication::{
    ProcessGates, PublishError, PublishReport, PublishRequest, publish_package,
};
use crate::registry::{DEFAULT_REGISTRY_URL, RegistryContext};

use super::publish::RemoteOptions;

/// `actus publish --package <owner>/<name> [--to <registry>] [--out <dir>]`:
/// prepares the pull request to the registry's index (ADR-0139 rule R11).
pub(super) fn publish_to_registry(manifest: &Path, options: &RemoteOptions) -> i32 {
    match prepare(manifest, options) {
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

fn prepare(manifest: &Path, options: &RemoteOptions) -> Result<PublishReport, String> {
    let package = options.package.as_deref().unwrap_or_default();
    let parsed = publishable_manifest(manifest).map_err(|error| error.to_string())?;
    let registry_url = registry_url(options.to.as_deref(), &parsed.registries)?;
    let project = manifest.parent().unwrap_or_else(|| Path::new("."));
    let out = options.out.clone().unwrap_or_else(|| default_out(project, package, &parsed.version));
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
fn registry_url(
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

fn default_out(project: &Path, package: &str, version: &Version) -> PathBuf {
    project
        .join("target")
        .join("actus-publish")
        .join(package.replace('/', "-"))
        .join(version.to_string())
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
