use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::configuration::CompilerConfiguration;

#[derive(Debug)]
pub struct NativeLinkError {
    message: String,
    code: Option<&'static str>,
}

impl NativeLinkError {
    fn plain(message: impl Into<String>) -> Self {
        Self { message: message.into(), code: None }
    }

    /// The code of a toolchain failure (E1880, E1881, E1883), if this is one.
    pub fn code(&self) -> Option<&'static str> {
        self.code
    }

    /// The complete line to print for a toolchain failure, which names no file:
    /// `error[E####]: message`. `None` for a failure of the link itself.
    pub fn report(&self) -> Option<String> {
        let diagnostic = crate::diagnostics::Diagnostic::error(
            self.code?,
            crate::lexer::SourceSpan::new(0, 0),
            &self.message,
        );
        Some(crate::diagnostics::render_unlocated_diagnostic(&diagnostic))
    }
}

impl From<crate::configuration::ConfigurationError> for NativeLinkError {
    fn from(error: crate::configuration::ConfigurationError) -> Self {
        Self { message: error.to_string(), code: Some(error.code()) }
    }
}

impl std::fmt::Display for NativeLinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for NativeLinkError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkerPlan {
    linker: OsString,
    arguments: Vec<OsString>,
}

impl LinkerPlan {
    /// Plans the link of `objects` into `executable`.
    ///
    /// On a Windows host, a hosted MSVC link with no explicit linker uses the
    /// bundled `ld.lld` in the COFF flavor (REQ-CLI-0012), and one without
    /// `LIB` gets the discovered toolset and SDK directories as `/LIBPATH:`
    /// arguments, or fails with E1883 before any linker runs (REQ-CLI-0013,
    /// REQ-CLI-0016).
    pub fn from_configuration(
        objects: &[&Path],
        executable: &Path,
        configuration: &CompilerConfiguration,
    ) -> Result<Self, NativeLinkError> {
        if objects.is_empty() {
            return Err(NativeLinkError::plain("link requires at least one object".to_owned()));
        }
        let flavor = configuration.linker_flavor();
        let bundled = if cfg!(windows)
            && flavor == crate::configuration::LinkerFlavor::Msvc
            && configuration.entry_contract() == crate::configuration::EntryContract::Hosted
            && !configuration.linker_is_explicit()
        {
            crate::configuration::resolution::bundled_hosted_coff_linker(configuration.target())?
        } else {
            None
        };
        let choice = choose_linker(
            configuration.linker(),
            configuration.linker_is_explicit(),
            bundled,
            flavor,
        );
        let search_paths =
            if configuration.entry_contract() == crate::configuration::EntryContract::Hosted {
                crate::configuration::library_search_paths(configuration.target())?
            } else {
                Vec::new()
            };
        Self::assemble(objects, executable, configuration, choice, &search_paths)
    }

    /// Builds the plan from a linker choice and the library directories that
    /// the MSVC link needs besides the manifest's own.
    fn assemble(
        objects: &[&Path],
        executable: &Path,
        configuration: &CompilerConfiguration,
        choice: LinkerChoice,
        search_paths: &[PathBuf],
    ) -> Result<Self, NativeLinkError> {
        let linker = choice.program;
        let mut arguments = Vec::new();
        if choice.lld_coff_driver {
            arguments.extend([OsString::from("-flavor"), OsString::from("link")]);
        }
        if let Some(linker_script) = configuration.linker_script() {
            if configuration.linker_flavor() != crate::configuration::LinkerFlavor::Gnu {
                return Err(NativeLinkError::plain(
                    "linker_script is currently supported only by the GNU linker flavor".to_owned(),
                ));
            }
            arguments.extend([OsString::from("-T"), linker_script.as_os_str().to_os_string()]);
        }
        arguments.extend(objects.iter().map(|object| object.as_os_str().to_os_string()));
        append_link_inputs(&mut arguments, configuration, search_paths)?;
        arguments.extend(
            configuration
                .linker_flavor()
                .output_arguments(executable)
                .into_iter()
                .map(OsString::from),
        );
        Ok(Self { linker, arguments })
    }

    pub fn linker(&self) -> &OsStr {
        &self.linker
    }

    pub fn arguments(&self) -> &[OsString] {
        &self.arguments
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.linker);
        command.args(&self.arguments);
        command
    }
}

pub fn link_object(
    object: &Path,
    executable: &Path,
    configuration: &CompilerConfiguration,
) -> Result<(), NativeLinkError> {
    link_objects(&[object], executable, configuration)
}

pub fn link_objects(
    objects: &[&Path],
    executable: &Path,
    configuration: &CompilerConfiguration,
) -> Result<(), NativeLinkError> {
    let plan = LinkerPlan::from_configuration(objects, executable, configuration)?;
    let output = run_link_command(&plan)?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let status = output
        .status
        .code()
        .map_or_else(|| "terminated without an exit code".to_owned(), |code| code.to_string());
    let arguments = plan
        .arguments
        .iter()
        .map(|argument| argument.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
    Err(NativeLinkError::plain(format!(
        "linker `{}` failed with status {status}: stderr=`{}` stdout=`{}` command=`{} {arguments}`",
        plan.linker.to_string_lossy(),
        stderr.trim(),
        stdout.trim(),
        plan.linker.to_string_lossy()
    )))
}

fn append_link_inputs(
    arguments: &mut Vec<OsString>,
    configuration: &CompilerConfiguration,
    search_paths: &[PathBuf],
) -> Result<(), NativeLinkError> {
    append_runtime_inputs(arguments, configuration)?;
    for path in configuration.library_paths() {
        arguments.push(OsString::from(configuration.linker_flavor().library_path_argument(path)));
    }
    for path in search_paths {
        arguments.push(OsString::from(configuration.linker_flavor().library_path_argument(path)));
    }
    for library in configuration.libraries() {
        arguments.extend(
            configuration
                .linker_flavor()
                .library_arguments(
                    library.name(),
                    matches!(library.kind(), crate::configuration::LibraryKind::Static),
                )
                .into_iter()
                .map(OsString::from),
        );
    }
    Ok(())
}

fn append_runtime_inputs(
    arguments: &mut Vec<OsString>,
    configuration: &CompilerConfiguration,
) -> Result<(), NativeLinkError> {
    if configuration.host_runtime_enabled()
        && let Some(runtime_archive) =
            crate::runtime::runtime_archive_path().map_err(|message| NativeLinkError {
                message,
                code: Some(
                    crate::diagnostics::DiagnosticCode::STRICT_BUNDLED_COMPONENT_MISSING.as_str(),
                ),
            })?
    {
        arguments.push(runtime_archive.as_os_str().to_os_string());
        arguments.extend(
            configuration.linker_flavor().runtime_library_arguments().iter().map(OsString::from),
        );
    }
    if cfg!(feature = "llvm")
        && configuration.entry_contract() == crate::configuration::EntryContract::Freestanding
        && configuration.target().arm32_profile().is_some()
    {
        let builtins = crate::configuration::resolution::bundled_builtins(configuration.target())
            .map_err(NativeLinkError::from)?;
        arguments.push(builtins.into_os_string());
    }
    Ok(())
}

fn run_link_command(plan: &LinkerPlan) -> Result<std::process::Output, NativeLinkError> {
    let mut command = plan.command();
    crate::scratch::output(&mut command)
        .map_err(|error| NativeLinkError::plain(format!("cannot execute linker: {error}")))
}

/// The linker a plan runs and whether it is LLD's driver, which then needs the
/// `-flavor link` arguments first to act as the COFF linker.
struct LinkerChoice {
    program: OsString,
    lld_coff_driver: bool,
}

/// REQ-CLI-0012: a link with no explicit linker uses the bundled `ld.lld`
/// when there is one (`bundled`) and an explicit linker is never replaced. The
/// COFF flavor is selected for the bundled `ld.lld` and for `rust-lld`.
fn choose_linker(
    configured: &OsStr,
    explicit: bool,
    bundled: Option<OsString>,
    flavor: crate::configuration::LinkerFlavor,
) -> LinkerChoice {
    let msvc = flavor == crate::configuration::LinkerFlavor::Msvc;
    match bundled {
        Some(program) if !explicit && msvc => LinkerChoice { program, lld_coff_driver: true },
        _ => LinkerChoice {
            program: configured.to_os_string(),
            lld_coff_driver: msvc && is_rust_lld(configured),
        },
    }
}

fn is_rust_lld(linker: &std::ffi::OsStr) -> bool {
    linker
        .to_string_lossy()
        .rsplit(['/', '\\'])
        .next()
        .and_then(|name| name.strip_suffix(".exe").or(Some(name)))
        .is_some_and(|name| name.eq_ignore_ascii_case("rust-lld"))
}

#[cfg(test)]
mod tests {
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    use super::LinkerPlan;
    use crate::target::LinkerFlavor;

    #[test]
    fn isolates_gnu_static_flags() {
        assert_eq!(
            LinkerFlavor::Gnu.library_arguments("math", true),
            ["-Wl,-Bstatic", "-lmath", "-Wl,-Bdynamic"]
        );
    }

    #[test]
    fn emits_platform_specific_library_arguments() {
        assert_eq!(
            LinkerFlavor::Apple.library_arguments("math", true),
            ["-Wl,-force_load,libmath.a"]
        );
        assert_eq!(LinkerFlavor::Msvc.library_arguments("math", false), ["math.lib"]);
    }

    #[test]
    fn emits_library_search_path_for_each_linker() {
        let path = Path::new("/tmp/actus-libs");
        assert_eq!(LinkerFlavor::Gnu.library_path_argument(path), "-L/tmp/actus-libs");
        assert_eq!(LinkerFlavor::Apple.library_path_argument(path), "-L/tmp/actus-libs");
        assert_eq!(LinkerFlavor::Msvc.library_path_argument(path), "/LIBPATH:/tmp/actus-libs");
    }

    #[test]
    fn emits_platform_specific_output_arguments() {
        let path = Path::new("/tmp/actus-output");
        assert_eq!(LinkerFlavor::Gnu.output_arguments(path), ["-o", "/tmp/actus-output"]);
        assert_eq!(LinkerFlavor::Apple.output_arguments(path), ["-o", "/tmp/actus-output"]);
        assert_eq!(LinkerFlavor::Msvc.output_arguments(path), ["/OUT:/tmp/actus-output"]);
    }

    #[test]
    fn emits_msvc_runtime_library_arguments() {
        let libraries = LinkerFlavor::Msvc.runtime_library_arguments();
        assert!(libraries.contains(&"kernel32.lib"));
        assert!(libraries.contains(&"libcmt.lib"));
        assert!(libraries.contains(&"ws2_32.lib"));
        assert!(libraries.contains(&"synchronization.lib"));
        assert!(LinkerFlavor::Gnu.runtime_library_arguments().is_empty());
    }

    fn msvc_configuration() -> crate::configuration::CompilerConfiguration {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let manifest = std::env::temp_dir().join(format!(
            "actus-linker-msvc-{}-{}.toml",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(
            &manifest,
            "[package]\nname = \"msvc_plan\"\nversion = \"1.0.0\"\n\n[build]\ntarget = \"x86_64-pc-windows-msvc\"\n",
        )
        .expect("write the MSVC manifest");
        let configuration = crate::configuration::CompilerConfiguration::from_manifest(&manifest)
            .expect("the MSVC manifest loads");
        let _ = std::fs::remove_file(manifest);
        configuration
    }

    fn plan_arguments(plan: &LinkerPlan) -> Vec<String> {
        plan.arguments().iter().map(|argument| argument.to_string_lossy().into_owned()).collect()
    }

    /// REQ-CLI-0012, REQ-CLI-0013, BUG-0036
    #[test]
    fn the_bundled_lld_plan_selects_the_coff_flavor_first_and_carries_the_library_paths() {
        let configuration = msvc_configuration();
        let choice = super::choose_linker(
            configuration.linker(),
            false,
            Some(OsString::from("C:\\Actus\\lib\\actus\\bin\\ld.lld.exe")),
            LinkerFlavor::Msvc,
        );
        let search = [PathBuf::from("C:\\VC\\lib\\x64"), PathBuf::from("C:\\Kits\\um\\x64")];
        let plan = LinkerPlan::assemble(
            &[Path::new("root.o")],
            Path::new("out.exe"),
            &configuration,
            choice,
            &search,
        )
        .expect("the plan builds");
        assert_eq!(plan.linker(), OsStr::new("C:\\Actus\\lib\\actus\\bin\\ld.lld.exe"));
        let arguments = plan_arguments(&plan);
        assert_eq!(arguments[..3], ["-flavor", "link", "root.o"]);
        assert!(arguments.contains(&"/LIBPATH:C:\\VC\\lib\\x64".to_owned()), "{arguments:?}");
        assert!(arguments.contains(&"/LIBPATH:C:\\Kits\\um\\x64".to_owned()), "{arguments:?}");
        assert!(arguments.contains(&"/OUT:out.exe".to_owned()), "{arguments:?}");
    }

    /// REQ-CLI-0012
    #[test]
    fn an_explicit_linker_is_kept_as_it_is() {
        let configuration = msvc_configuration();
        let bundled = Some(OsString::from("ld.lld.exe"));
        let choice =
            super::choose_linker(OsStr::new("my-link.exe"), true, bundled, LinkerFlavor::Msvc);
        let plan = LinkerPlan::assemble(
            &[Path::new("root.o")],
            Path::new("out.exe"),
            &configuration,
            choice,
            &[],
        )
        .expect("the plan builds");
        assert_eq!(plan.linker(), OsStr::new("my-link.exe"));
        assert_eq!(plan_arguments(&plan)[0], "root.o");
    }

    /// REQ-CLI-0012
    #[test]
    fn without_a_bundled_toolchain_the_default_linker_stays() {
        let choice =
            super::choose_linker(OsStr::new("lld-link.exe"), false, None, LinkerFlavor::Msvc);
        assert_eq!(choice.program, OsStr::new("lld-link.exe"));
        assert!(!choice.lld_coff_driver);
    }

    #[test]
    fn identifies_the_rust_lld_driver() {
        assert!(super::is_rust_lld(OsStr::new("rust-lld.exe")));
        assert!(super::is_rust_lld(OsStr::new("C:\\Rust\\rust-lld.exe")));
        assert!(!super::is_rust_lld(OsStr::new("lld-link.exe")));
    }
}
