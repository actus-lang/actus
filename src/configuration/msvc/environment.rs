use std::path::PathBuf;
use std::process::Command;

use target_lexicon::Architecture;

use super::discovery::{HostProbe, discover};
use crate::configuration::ConfigurationError;
use crate::diagnostics::STRICT_WINDOWS_LIBRARIES_MISSING;
use crate::target::{LinkerFlavor, TargetSpec};

/// The directory names that Windows uses for an architecture in `lib\<arch>`
/// (REQ-CLI-0017); `None` for an architecture without a Windows layout.
pub(super) fn windows_architecture(architecture: &Architecture) -> Option<&'static str> {
    match architecture {
        Architecture::X86_64 | Architecture::X86_64h => Some("x64"),
        Architecture::Aarch64(_) => Some("arm64"),
        Architecture::X86_32(_) => Some("x86"),
        _ => None,
    }
}

/// The `/LIBPATH:` directories a hosted Windows link needs beyond the ones the
/// manifest names: none when the host is not Windows, the flavor is not MSVC
/// or `LIB` is set, otherwise the discovered toolset and SDK directories.
/// Failing here, before the linker runs, names what is missing (REQ-CLI-0016).
pub(crate) fn library_search_paths(
    target: &TargetSpec,
) -> Result<Vec<PathBuf>, ConfigurationError> {
    if !cfg!(windows) || target.linker_flavor() != LinkerFlavor::Msvc {
        return Ok(Vec::new());
    }
    search_paths(&SystemProbe, target)
}

/// REQ-CLI-0013, REQ-CLI-0016, REQ-CLI-0017.
pub(super) fn search_paths(
    probe: &dyn HostProbe,
    target: &TargetSpec,
) -> Result<Vec<PathBuf>, ConfigurationError> {
    if probe.variable("LIB").is_some() {
        return Ok(Vec::new());
    }
    let Some(architecture) = windows_architecture(&target.architecture) else {
        return Err(ConfigurationError::environment(
            STRICT_WINDOWS_LIBRARIES_MISSING,
            format!(
                "cannot link for `{}`: no Windows library layout is known for architecture `{}` and LIB is not set",
                target.triple(),
                target.architecture
            ),
        ));
    };
    discover(probe, architecture).map_err(|missing| {
        ConfigurationError::environment(
            STRICT_WINDOWS_LIBRARIES_MISSING,
            missing.message(&target.triple().to_string()),
        )
    })
}

/// The first non-empty line of the output of `vswhere.exe`: the installation path.
pub(super) fn parse_installation_path(output: &str) -> Option<PathBuf> {
    output.lines().map(str::trim).find(|line| !line.is_empty()).map(PathBuf::from)
}

/// The value of `KitsRoot10` in the output of `reg.exe query`, for example
/// `    KitsRoot10    REG_SZ    C:\Program Files (x86)\Windows Kits\10\`.
pub(super) fn parse_kits_root(output: &str) -> Option<PathBuf> {
    output.lines().map(str::trim).find_map(|line| {
        let rest = line.strip_prefix("KitsRoot10")?;
        let value = rest.split_once("REG_SZ")?.1.trim();
        (!value.is_empty()).then(|| PathBuf::from(value))
    })
}

/// The real machine: the process environment, `vswhere.exe` and `reg.exe`.
struct SystemProbe;

impl HostProbe for SystemProbe {
    fn variable(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|value| !value.is_empty())
    }

    fn visual_studio_installation(&self) -> Option<PathBuf> {
        let files = self.variable("ProgramFiles(x86)")?;
        let vswhere = PathBuf::from(files)
            .join("Microsoft Visual Studio")
            .join("Installer")
            .join("vswhere.exe");
        let output = Command::new(vswhere)
            .args(["-latest", "-products", "*", "-requires"])
            .arg("Microsoft.VisualStudio.Component.VC.Tools.x86.x64")
            .args(["-property", "installationPath"])
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
            .and_then(|text| parse_installation_path(&text))
    }

    fn windows_kits_root(&self) -> Option<PathBuf> {
        let reg = self.variable("SystemRoot").map_or_else(
            || PathBuf::from("reg.exe"),
            |root| PathBuf::from(root).join("System32").join("reg.exe"),
        );
        let output = Command::new(reg)
            .args(["query", "HKLM\\SOFTWARE\\Microsoft\\Windows Kits\\Installed Roots"])
            .args(["/v", "KitsRoot10", "/reg:32"])
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
            .and_then(|text| parse_kits_root(&text))
    }
}
