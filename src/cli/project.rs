use crate::cli::terminal_output::{errln, outln};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::configuration::{ActusLock, PackageKind, RuntimeProfile};

const MANIFEST: &str = "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n{entry}\n[build]\ntarget = \"host\"\nprofile = \"debug\"{runtime}\n";
const MAIN_SOURCE: &str = "\"\"\"Entry point of the new program: print a greeting to standard output.\"\"\"\nverb main() {\n    println(string: \"Hello, world!\");\n}\n";
/// REQ-PKG-0066
const GITIGNORE: &str = "/capsula/\n*.o\n*.bin\n*.actus\n";
/// The sources of the library template of `actus new --lib` and
/// `actus init --lib` (ADR-0140, REQ-PKG-0063).
const LIBRARY_ROOT: &str = "\"\"\"\nRoot of the library: it opens the modules the library exports.\n\"\"\"\n\n\"\"\"Re-export the example module of whole-number helpers.\"\"\"\nopen numbers;\n";

const MODULE_FACADE: &str = "\"\"\"\nThe `numbers` module: whole-number helpers.\n\nThe facade is the public gateway of the module. It opens the declarations of\nits sibling files that other modules may use.\n\"\"\"\n\n\"\"\"Re-export the increment operation.\"\"\"\nopen increment;\n";

const MODULE_VERB: &str = "\"\"\"\nAdds one to a whole number.\n\nInputs: `value` is observed; the caller keeps it unchanged.\nOutputs: `value` plus one.\nErrors: none.\nSide effects: none.\n\"\"\"\nopen verb increment(abs value: Int) -> Int {\n    return value + 1;\n}\n";

const MODULE_TEST: &str = "\"\"\"\nChecks that `increment` adds one to its input.\n\nInputs: none.\nOutputs: zero when the sum is correct.\nErrors: none.\nSide effects: none.\n\"\"\"\nmeta test\nverb increment_adds_one() -> Int {\n    return increment(value: abs 1) - 2;\n}\n";

struct ProjectOptions {
    kind: PackageKind,
    vcs: bool,
    runtime: RuntimeProfile,
    path: PathBuf,
}

/// `actus new` takes the project name and its options in either order: the name is
/// the one argument that is not an option (BUG-0188).
pub(super) fn new_command(arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_options(arguments, true) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    if options.path.exists() {
        errln!("error: project path `{}` already exists", options.path.display());
        return 1;
    }
    let package_name = options
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .or_else(|| options.path.to_str())
        .unwrap_or_default()
        .to_owned();
    if let Err(error) = create_project(&options.path, &package_name, &options) {
        errln!("error: {error}");
        return 1;
    }
    outln!("created `{}`", options.path.display());
    print_next_steps(&options.path, true, options.kind);
    0
}

pub(super) fn init_command(arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_options(arguments, false) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    if let Err(error) = initialize_project(&options.path, &options) {
        errln!("error: {error}");
        return 1;
    }
    outln!("initialized `{}`", options.path.display());
    print_next_steps(&options.path, false, options.kind);
    0
}

fn print_next_steps(path: &Path, include_directory_change: bool, kind: PackageKind) {
    outln!("");
    outln!("Next steps:");
    if include_directory_change {
        outln!("  cd {}", path.display());
    }
    outln!("  actus check");
    if kind == PackageKind::Library {
        outln!("  actus test");
        return;
    }
    outln!("  actus build --emit exe");
    outln!("  actus build --release --emit exe");
    outln!("  actus run");
}

/// The options of `new` and `init`, before or after the project name that `new`
/// takes; `init` takes no name, and a second name is an unexpected argument.
///
/// REQ-CLI-0033, BUG-0188
fn parse_options(
    mut arguments: impl Iterator<Item = String>,
    create_path: bool,
) -> Result<ProjectOptions, String> {
    let mut vcs = true;
    let mut kind = PackageKind::Program;
    // New projects use the hosted standard library; `--runtime core` opts out.
    let mut runtime = RuntimeProfile::Std;
    let mut name = None;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--no-git" => vcs = false,
            "--lib" => kind = PackageKind::Library,
            "--vcs" => match arguments.next().as_deref() {
                Some("none") => vcs = false,
                Some("git") => vcs = true,
                Some(value) => return Err(format!("unsupported VCS `{value}`")),
                None => return Err("missing value after `--vcs`".to_owned()),
            },
            "--runtime" => {
                runtime = parse_runtime(arguments.next().as_deref())?;
            }
            _ if create_path && name.is_none() && !super::input::is_option_like(&argument) => {
                name = Some(argument);
            }
            _ => {
                let command = if create_path { "new" } else { "init" };
                return Err(super::input::argument_error(command, &argument));
            }
        }
    }
    let path = if create_path {
        PathBuf::from(name.ok_or_else(|| "missing project name".to_owned())?)
    } else {
        std::env::current_dir()
            .map_err(|error| format!("cannot read current directory: {error}"))?
    };
    Ok(ProjectOptions { kind, vcs, runtime, path })
}

fn parse_runtime(value: Option<&str>) -> Result<RuntimeProfile, String> {
    match value {
        Some("core") => Ok(RuntimeProfile::Core),
        Some("std") => Ok(RuntimeProfile::Std),
        Some("freestanding") => Err(
            "`--runtime freestanding` requires an explicit target; use the target-aware project workflow"
                .to_owned(),
        ),
        Some(value) => Err(format!("unsupported runtime profile `{value}`")),
        None => Err("missing value after `--runtime`".to_owned()),
    }
}

fn create_project(path: &Path, name: &str, options: &ProjectOptions) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|error| format!("cannot create project: {error}"))?;
    initialize_project_files(path, name, options)?;
    initialize_vcs(path, options.vcs)
}

fn initialize_project(path: &Path, options: &ProjectOptions) -> Result<(), String> {
    if path.join("Actus.toml").exists() {
        return Err(format!("`{}` is already an Actus project", path.display()));
    }
    initialize_project_files(path, "project", options)?;
    initialize_vcs(path, options.vcs)
}

fn initialize_project_files(
    path: &Path,
    name: &str,
    options: &ProjectOptions,
) -> Result<(), String> {
    let source = path.join("src");
    fs::create_dir_all(&source).map_err(|error| format!("cannot create src/: {error}"))?;
    fs::write(path.join("Actus.toml"), manifest_for(name, options.kind, options.runtime))
        .map_err(|error| format!("cannot write Actus.toml: {error}"))?;
    match options.kind {
        PackageKind::Program => fs::write(source.join("main.act"), MAIN_SOURCE)
            .map_err(|error| format!("cannot write src/main.act: {error}"))?,
        PackageKind::Library => write_library_sources(&source)?,
    }
    fs::write(path.join(".gitignore"), GITIGNORE)
        .map_err(|error| format!("cannot write .gitignore: {error}"))?;
    write_needed_lockfile(path)
}

/// Writes `Actus.lock` with the new project when it has something to lock, so
/// that `actus check` passes in it without a further step (ADR-0009).
fn write_needed_lockfile(path: &Path) -> Result<(), String> {
    let manifest = path.join("Actus.toml");
    let lockfile =
        ActusLock::generate_from_manifest(&manifest).map_err(|error| error.to_string())?;
    if lockfile.is_needed() {
        lockfile.write(&path.join("Actus.lock")).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The manifest of a new project: `kind = "library"` (and no `entry`) for a library.
///
/// REQ-PKG-0063
fn manifest_for(name: &str, kind: PackageKind, runtime: RuntimeProfile) -> String {
    let entry = match kind {
        PackageKind::Program => "entry = \"main\"\n",
        PackageKind::Library => "kind = \"library\"\n",
    };
    let runtime = match runtime {
        RuntimeProfile::Core => String::new(),
        RuntimeProfile::Std => "\nruntime = \"std\"".to_owned(),
        RuntimeProfile::Freestanding => unreachable!("freestanding templates are rejected"),
    };
    MANIFEST.replace("{name}", name).replace("{entry}", entry).replace("{runtime}", &runtime)
}

fn initialize_vcs(path: &Path, requested: bool) -> Result<(), String> {
    if !requested || has_git_ancestor(path) {
        return Ok(());
    }
    let mut command = Command::new("git");
    command.args(["-c", "init.defaultBranch=main", "init"]).arg(path);
    let status = crate::scratch::status(&mut command)
        .map_err(|error| format!("cannot initialize git: {error}"))?;
    if status.success() { Ok(()) } else { Err("git init failed".to_owned()) }
}

fn has_git_ancestor(path: &Path) -> bool {
    path.ancestors().any(|directory| directory.join(".git").exists())
}

/// Writes the library root `lib.act` and the example module `numbers` with its
/// facade, one documented open verb and a test in the module's `tests`
/// directory, below `source`.
fn write_library_sources(source: &Path) -> Result<(), String> {
    let files = [
        ("lib.act", LIBRARY_ROOT),
        ("numbers/numbers.act", MODULE_FACADE),
        ("numbers/increment.act", MODULE_VERB),
        ("numbers/tests/increment.act", MODULE_TEST),
    ];
    for (relative, text) in files {
        let path = source.join(relative);
        let directory = path.parent().unwrap_or(source);
        fs::create_dir_all(directory)
            .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
        fs::write(&path, text).map_err(|error| format!("cannot write src/{relative}: {error}"))?;
    }
    Ok(())
}
