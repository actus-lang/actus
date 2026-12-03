use std::path::{Path, PathBuf};

/// What the discovery asks of the machine. The real answers come from the
/// process environment, `vswhere.exe` and the registry; a test gives fixed ones.
pub(super) trait HostProbe {
    /// The value of an environment variable; `None` when it is unset or empty.
    fn variable(&self, name: &str) -> Option<String>;
    /// The `installationPath` that `vswhere.exe` reports for the latest Visual
    /// Studio with the MSVC x86/x64 tools, if it reports one.
    fn visual_studio_installation(&self) -> Option<PathBuf>;
    /// The `KitsRoot10` value of the registry, if it has one.
    fn windows_kits_root(&self) -> Option<PathBuf>;
}

/// The part of the libraries that was not found, with the places that were
/// searched for it. `None` means that part was found.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct MissingLibraries {
    pub(super) toolset: Option<Vec<String>>,
    pub(super) sdk: Option<Vec<String>>,
}

impl MissingLibraries {
    /// The message of the failure: what is missing, where it was searched and
    /// what to install (REQ-CLI-0016).
    pub(super) fn message(&self, triple: &str) -> String {
        let what = match (&self.toolset, &self.sdk) {
            (Some(_), Some(_)) => "the MSVC toolset and the Windows SDK libraries",
            (Some(_), None) => "the MSVC toolset libraries",
            _ => "the Windows SDK libraries",
        };
        let mut searched = Vec::new();
        if let Some(places) = &self.toolset {
            searched.push(format!("MSVC toolset: {}", places.join("; ")));
        }
        if let Some(places) = &self.sdk {
            searched.push(format!("Windows SDK: {}", places.join("; ")));
        }
        format!(
            "cannot link for `{triple}`: LIB is not set and {what} were not found. Searched: {}. \
             Install \"Build Tools for Visual Studio\" with the \"Desktop development with C++\" \
             workload, which brings the MSVC toolset and a Windows SDK, or run actus from a \
             Developer Command Prompt, which sets LIB",
            searched.join(" | ")
        )
    }
}

/// The library directories of the MSVC toolset and the Windows SDK for `arch`
/// (`x64`, `arm64` or `x86`), in the order they are passed to the linker: the
/// toolset, then the SDK `um` directory, then the SDK `ucrt` directory.
///
/// REQ-CLI-0013, REQ-CLI-0014, REQ-CLI-0015.
pub(super) fn discover(
    probe: &dyn HostProbe,
    arch: &str,
) -> Result<Vec<PathBuf>, MissingLibraries> {
    let toolset = find_toolset(probe, arch);
    let sdk = find_sdk(probe, arch);
    match (toolset, sdk) {
        (Ok(toolset), Ok(sdk)) => {
            let mut paths = vec![toolset];
            paths.extend(sdk);
            Ok(paths)
        }
        (toolset, sdk) => Err(MissingLibraries { toolset: toolset.err(), sdk: sdk.err() }),
    }
}

/// The toolset `lib\<arch>` directory: `VCToolsInstallDir` first, then the
/// highest toolset of the Visual Studio that `vswhere.exe` names (REQ-CLI-0014).
fn find_toolset(probe: &dyn HostProbe, arch: &str) -> Result<PathBuf, Vec<String>> {
    let mut searched = Vec::new();
    match probe.variable("VCToolsInstallDir") {
        Some(directory) => {
            let library = Path::new(&directory).join("lib").join(arch);
            if library.join("libcmt.lib").is_file() {
                return Ok(library);
            }
            searched
                .push(format!("VCToolsInstallDir `{directory}` has no lib\\{arch}\\libcmt.lib"));
        }
        None => searched.push("VCToolsInstallDir is not set".to_owned()),
    }
    let Some(installation) = probe.visual_studio_installation() else {
        searched.push(
            "vswhere.exe found no Visual Studio with the MSVC C++ tools (component \
             Microsoft.VisualStudio.Component.VC.Tools.x86.x64)"
                .to_owned(),
        );
        return Err(searched);
    };
    let toolsets = installation.join("VC").join("Tools").join("MSVC");
    let complete = |toolset: &Path| {
        let library = toolset.join("lib").join(arch);
        library.join("libcmt.lib").is_file().then_some(library)
    };
    highest_complete(&toolsets, complete).ok_or_else(|| {
        searched.push(format!(
            "no `<version>` under `{}` has lib\\{arch}\\libcmt.lib",
            toolsets.display()
        ));
        searched
    })
}

/// The SDK `um\<arch>` and `ucrt\<arch>` directories: `WindowsSdkDir` with
/// `WindowsSDKLibVersion` first, then the highest complete version under the
/// registry root of the Windows Kits and under the default root (REQ-CLI-0015).
fn find_sdk(probe: &dyn HostProbe, arch: &str) -> Result<Vec<PathBuf>, Vec<String>> {
    let mut searched = Vec::new();
    match (probe.variable("WindowsSdkDir"), probe.variable("WindowsSDKLibVersion")) {
        (Some(directory), Some(version)) => {
            let version = version.trim_matches(['\\', '/']);
            let root = Path::new(&directory).join("Lib").join(version);
            if let Some(libraries) = sdk_libraries(&root, arch) {
                return Ok(libraries);
            }
            searched.push(format!(
                "WindowsSdkDir `{directory}` version `{version}` lacks um\\{arch}\\kernel32.lib or ucrt\\{arch}\\libucrt.lib"
            ));
        }
        _ => searched.push("WindowsSdkDir and WindowsSDKLibVersion are not both set".to_owned()),
    }
    let mut roots = Vec::new();
    match probe.windows_kits_root() {
        Some(root) => roots.push(("registry KitsRoot10", root)),
        None => searched.push("registry KitsRoot10 is not set".to_owned()),
    }
    if let Some(files) = probe.variable("ProgramFiles(x86)") {
        let root = Path::new(&files).join("Windows Kits").join("10");
        if !roots.iter().any(|(_, known)| known == &root) {
            roots.push(("default root", root));
        }
    }
    for (origin, root) in roots {
        let libraries = root.join("Lib");
        if let Some(found) = highest_complete(&libraries, |version| sdk_libraries(version, arch)) {
            return Ok(found);
        }
        searched.push(format!(
            "{origin} `{}`: no Lib\\<version> has um\\{arch}\\kernel32.lib and ucrt\\{arch}\\libucrt.lib",
            root.display()
        ));
    }
    Err(searched)
}

/// The `um` and `ucrt` directories of one SDK version, when it has both
/// `kernel32.lib` and `libucrt.lib` for `arch`.
fn sdk_libraries(version: &Path, arch: &str) -> Option<Vec<PathBuf>> {
    let user_mode = version.join("um").join(arch);
    let universal = version.join("ucrt").join(arch);
    (user_mode.join("kernel32.lib").is_file() && universal.join("libucrt.lib").is_file())
        .then(|| vec![user_mode, universal])
}

/// The result of `complete` for the highest-numbered subdirectory of `parent`
/// for which it gives one. Versions compare number by number, so `14.10` is
/// above `14.9`; equal numbers compare by name, so the order is deterministic.
fn highest_complete<T>(parent: &Path, complete: impl Fn(&Path) -> Option<T>) -> Option<T> {
    let mut versions: Vec<(Vec<u64>, String, PathBuf)> = std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let numbers = name.split('.').map(|part| part.parse().unwrap_or(0)).collect();
            (numbers, name, entry.path())
        })
        .collect();
    versions.sort_by(|left, right| (&right.0, &right.1).cmp(&(&left.0, &left.1)));
    versions.iter().find_map(|(_, _, path)| complete(path))
}
