use crate::cli::terminal_output::{errln, outln};
use std::env;
use std::fs;

use crate::diagnostics::{render_lex_error, render_parse_error, render_semantic_error};
use crate::lexer::scan;
use crate::parser::parse;

use super::{
    add, build, catalog, check, conformance, explain, fix, fmt, lock, login, lsp, mcp, project,
    publish, test_runner, vendor, version, watch, yank,
};

mod run {
    pub(super) use super::super::run::run_command;
}

/// The entry of the `actus` binary. Unlike `run_with_args`, it stops quietly when
/// the reader of stdout or stderr closes the pipe (`terminal_output`), and it takes what the
/// command made for itself with it, also when a signal ends it.
///
/// REQ-CLI-0035
pub fn run() -> i32 {
    super::terminal_output::enable_closed_stream_policy();
    if let Err(error) = crate::scratch::listen() {
        errln!("error: {error}");
        return 1;
    }
    crate::scratch::leave(run_with_args(env::args().skip(1)))
}

pub fn run_with_args(mut arguments: impl Iterator<Item = String>) -> i32 {
    let Some(command) = arguments.next() else {
        print_usage();
        return 2;
    };
    if is_help_flag(&command) {
        print_help();
        return 0;
    }
    if command == "--version" || command == "-V" {
        return version::version_command(arguments);
    }
    let remaining: Vec<String> = arguments.collect();
    if remaining.first().is_some_and(|argument| is_help_flag(argument)) {
        return print_command_help(&command);
    }
    dispatch_command(&command, remaining)
}

fn dispatch_command(command: &str, arguments: Vec<String>) -> i32 {
    let arguments = arguments.into_iter();
    match command {
        "build" => build::build_command(arguments),
        "run" => run::run_command(arguments),
        "check" => check::check_command(arguments),
        "new" => project::new_command(arguments),
        "init" => project::init_command(arguments),
        "test" => test_runner::test_command(arguments),
        "conformance" => conformance::conformance_command(arguments),
        "fix" => fix::fix_command(arguments),
        "fmt" => fmt::fmt_command(arguments),
        "lsp" => lsp::lsp_command(arguments),
        "mcp" => mcp::mcp_command(arguments),
        "lock" => lock::lock_command(arguments),
        "add" => add::add_command(arguments),
        "vendor" => vendor::vendor_command(arguments),
        "publish" => publish::publish_command(arguments),
        "login" => login::login_command(arguments),
        "logout" => login::logout_command(arguments),
        "whoami" => login::whoami_command(arguments),
        "search" => catalog::search_command(arguments),
        "info" => catalog::info_command(arguments),
        "yank" => yank::yank_command(arguments),
        "watch" => watch::watch_command(arguments),
        "version" => version::version_command(arguments),
        "parse" => parse_command(arguments),
        "explain" => explain::explain_command(arguments),
        _ => unknown_command(command),
    }
}

fn unknown_command(command: &str) -> i32 {
    errln!("error: unknown command `{command}`");
    print_usage();
    2
}

fn parse_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    let Some(path) = arguments.next() else {
        errln!("error: missing input file");
        print_usage();
        return 2;
    };
    if super::input::is_option_like(&path) {
        errln!("error: {}", super::input::argument_error("parse", &path));
        return 2;
    }
    if let Some(extra) = arguments.next() {
        errln!("error: {}", super::input::argument_error("parse", &extra));
        return 2;
    }
    parse_file(&path, true)
}

fn parse_file(path: &str, print_ast: bool) -> i32 {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            errln!("error: cannot read `{path}`: {error}");
            return 1;
        }
    };

    let (tokens, lex_errors) = scan(&source);
    if !lex_errors.is_empty() {
        for error in &lex_errors {
            errln!("{path}: {}", render_lex_error(&source, error));
        }
        return 1;
    }

    match parse(tokens) {
        Ok(program) if print_ast => {
            outln!("{program:#?}");
            0
        }
        Ok(program) => match crate::semantic::analyze(&program) {
            Ok(_) => {
                outln!("checked `{path}` successfully");
                0
            }
            Err(error) => {
                errln!("{path}: {}", render_semantic_error(&source, &error));
                1
            }
        },
        Err(error) => {
            errln!("{path}: {}", render_parse_error(&source, &error));
            1
        }
    }
}

fn print_usage() {
    errln!("{}", usage_text());
}

fn print_help() {
    outln!("{}", usage_text());
}

fn print_command_help(command: &str) -> i32 {
    let Some(text) = command_help_text(command) else {
        errln!("error: unknown command `{command}`");
        print_usage();
        return 2;
    };
    outln!("{text}");
    0
}

fn is_help_flag(argument: &str) -> bool {
    matches!(argument, "--help" | "-h")
}

fn usage_text() -> &'static str {
    "usage: actus <command> [options]\n\nCommands:\n  new      Create a new Actus project.\n  init     Initialize an existing directory as an Actus project.\n  check    Parse, resolve, and validate without code generation.\n  parse    Parse one source file and print its AST.\n  explain  Explain a diagnostic code, such as E1140.\n  build    Compile an object or executable from a file or project.\n  run      Build and execute a program once.\n  watch    Re-check or rebuild after source changes.\n  test     Discover and run `meta test` verbs.\n  conformance  Report source structure and size conformance.\n  fix      Apply the safe fixes of diagnostics.\n  fmt      Format Actus sources, or check formatting.\n  lsp      Serve the Language Server Protocol over stdio.\n  mcp      Serve the Model Context Protocol over stdio.\n  lock     Resolve registry dependencies into Actus.lock, or validate it.\n  add      Add a registry dependency to Actus.toml and lock it.\n  vendor   Copy the archives of Actus.lock into the project.\n  publish  Publish a package to a registry, or into a local registry.\n  login    Sign in to a registry with GitHub.\n  logout   Sign out of a registry.\n  whoami   Show whom the stored sign-in of a registry belongs to.\n  search   Search the package catalog of a registry.\n  info     Show the catalog entry of one package.\n  yank     Yank a published version, or take the yank back.\n\nRun `actus <command> --help` for command-specific options."
}

/// The help of the commands that work on packages and the lockfile.
fn package_command_help_text(command: &str) -> Option<&'static str> {
    match command {
        "lock" => Some(
            "usage: actus lock [--check | --upgrade [<local name>]] [--offline]\n\nResolve the registry dependencies of Actus.toml by minimal version selection and write the deterministic Actus.lock; a project without registry dependencies gets the lockfile of its local packages. It is the only command that resolves, reads a registry index and writes Actus.lock. When a package moves away from a version that was yanked, one line says so: `<owner>/<name> <old> was yanked; selected <new>`.\n\nWith `--check` the lockfile is only compared with the manifests (every requirement met, one version of each package, every entry reached, shapes and order) and with the cache, where an archive is present: no registry is read, so a later publish or yank cannot make the check fail.\n\nWith `--upgrade` the requirements of `Actus.toml` are raised first, to the newest published version that is not yanked and has the major of the requirement (`^` and `~` keep their operator; an exact `=` requirement and a range are left as they are), for every registry dependency or only for `<local name>`. Only those values of `Actus.toml` change. Then the lockfile is resolved.\n\nWith `--offline` only registries that are files (`file://`) are read.",
        ),
        "add" => Some(
            "usage: actus add <owner>/<name>[@<requirement>] [--as <local name>] [--registry <name>] [--offline]\n\nAdd a registry dependency to the `[dependencies]` table of Actus.toml and write Actus.lock. Without `@<requirement>` the requirement is `^` and the newest published version that is not yanked. The local name, the name a program imports, is the name of the package unless `--as` gives another; a name that the manifest already uses is an error. `--registry <name>` names an entry of `[registries]`; without it the default registry is used. If the lockfile cannot be resolved, Actus.toml is left as it was.\n\nWith `--offline` only registries that are files (`file://`) are read.",
        ),
        "vendor" => Some(
            "usage: actus vendor [dir] [--offline]\n\nCopy every archive that Actus.lock names into `dir` (default `vendor`) as `<owner>/<name>/<version>.tar`, each compared with the checksum of the lockfile, and record the directory in the `[vendor]` table of Actus.toml. A build with a `[vendor]` table reads the archives from there and contacts no registry. An archive that is already there with the right checksum is kept.\n\nWith `--offline` an archive that is not already there is an error.",
        ),
        "publish" => Some(
            "usage: actus publish [path] [--registry <dir>] [--cache <dir>]\n       actus publish [path] --package <owner>/<name> [--to <registry>] [--no-wait] [--offline]\n       actus publish [path] --package <owner>/<name> [--to <registry>] --out <dir> [--offline]\n\nWithout `--package`: validate and publish a local deterministic package archive into a local registry.\n\nWith `--package`: publish the package to a remote registry. The package must pass `actus check --strict` and `actus test --strict`, its version must not be published yet, it may not depend on a local `path` package or a git source, its name may not be a look-alike (equal once `_` is removed) of another name of the owner, and its public interface is compared with the highest earlier version of the same major, which needs the step of its changes (before 1.0 a breaking change needs a minor step). `--to` is a registry base URL or a name of `[registries]`; without it the default registry is used. The manifest must name `repository = \"https://github.com/<account>/<repository>\"`, and the package must be in a git work tree with a commit: every file the archive holds must be tracked and equal to `HEAD`, or the publication is refused at the gate `source` with the files listed.\n\nWithout `--out`, the command then sends the publication (the index line and the provenance record, not the archive; the registry builds its own) to the service named by the `service` field of the registry's `config.json`, signed in with the token of `actus login`, and waits for the outcome: `published <owner>/<name> <version>: <download URL>`, or `refused` with each finding of the check (exit 1), or `still running` with the address of the pull request when 20 minutes have passed (exit 1). `--no-wait` returns once the service accepted the publication and prints its address. A registry without a `service` cannot be published to directly; use `--out`. `--offline` refuses to send, because publishing needs the network.\n\nWith `--out <dir>` nothing is sent: the command writes `index/<owner>/<name>` with the new line added, `owners/<owner>`, the archive and `provenance/<owner>/<name>/<version>.json` (the commit, the directory of the package in the repository, the repository and the tag) into `<dir>`, ready for a pull request to the index repository. With `--offline` only a registry that is a directory (a checkout of the index repository) is read.",
        ),
        "login" => Some(
            "usage: actus login [--registry <name or URL>]\n\nSign in to a registry with GitHub. The command asks the registry's service (the `service` field of its `config.json`) for the client id of its GitHub App, prints a code and the address `https://github.com/login/device`, and waits until you confirm the code in the browser. It sends the GitHub token it receives once to the service, which answers with a registry token of its own. Only the registry token is kept, in `credentials.toml` of the Actus home directory (`ACTUS_HOME`, otherwise `~/.actus`), readable by you only and keyed by the registry URL; the GitHub token is dropped. `--registry` is a registry base URL or a name of `[registries]` in the `Actus.toml` of the current directory; without it the default registry is used. A registry without a `service` cannot be signed in to; publish to it with `actus publish --out`.",
        ),
        "logout" => Some(
            "usage: actus logout [--registry <name or URL>]\n\nSign out of a registry: the registry token is revoked at the service and removed from `credentials.toml` of the Actus home directory. When the service cannot be reached, the failure is reported and the local entry is removed anyway. `--registry` is as for `actus login`.",
        ),
        "whoami" => Some(
            "usage: actus whoami [--registry <name or URL>]\n\nShow whom the stored sign-in of a registry belongs to and until when it is valid: `<login> (github:<account id>) on <registry>, valid until <date>`, or `expired on <date>`. The command reads `credentials.toml` of the Actus home directory only and does not use the network; the token is never printed. Without a stored sign-in it prints `not signed in to <registry>` and exits with status 1. `--registry` is as for `actus login`.",
        ),
        "search" => Some(
            "usage: actus search <word>... [--registry <name or URL>]\n\nSearch the package catalog (`search.json`) of a registry. A package matches when every word occurs, without regard to case, in its name or its description; a package whose name holds more of the words is listed first. Each line is the name, the version and the description of the newest version, which the package author wrote. `--registry` is as for `actus login`; without it the default registry is searched. A registry without `search.json` is an error. `--offline` is refused, because the catalog is read from the registry.",
        ),
        "info" => Some(
            "usage: actus info <owner>/<name> [--registry <name or URL>]\n\nShow the catalog entry of one package, one fact per line: the name, the description, the newest version, the other versions, the runtime, the effects, the repository and the line `add: actus add <owner>/<name>`. It reads the same `search.json` as `actus search`, with the same `--registry`, and refuses `--offline`. A name the catalog does not hold is an error.",
        ),
        "yank" => Some(
            "usage: actus yank <owner>/<name>@<version> [--undo] [--reason <text>] [--registry <name or URL>] [--no-wait] [--offline]\n\nYank a published version, so that a new resolution does not select it; a lockfile that names it still builds, and the archive stays where it is. With `--undo` the yank is taken back. The command sends the request to the service named by the `service` field of the registry's `config.json`, signed in with the token of `actus login`, and waits for the outcome as `actus publish` does: `yanked <owner>/<name> <version>` (or `unyanked`) once the pull request is merged, or `refused` with each finding (exit 1), or `still running` with the address of the pull request when 20 minutes have passed (exit 1). `--no-wait` returns once the service accepted the request and prints its address. `--reason <text>` (at most 500 characters) is written into the body of the pull request for the record, and nowhere else. Only a person signed in with `actus login` can yank: the owner of the package, or for a package of an organisation a publisher that the organisation lists. `--registry` is as for `actus login`. `--offline` refuses to send, because yanking needs the network.",
        ),
        _ => None,
    }
}

fn command_help_text(command: &str) -> Option<&'static str> {
    match command {
        "new" => Some(
            "usage: actus new <name> [--lib] [--runtime core|std] [--no-git|--vcs none]\n\nCreate a new Actus project. The options may come before or after `<name>`. With `--lib` the project is a library (`kind = \"library\"`): its root is `src/lib.act`, which opens the modules the library exports, and it has no `main` verb.",
        ),
        "init" => Some(
            "usage: actus init [--lib] [--runtime core|std] [--no-git|--vcs none]\n\nInitialize the current directory as an Actus project. The options may come in any order. With `--lib` the project is a library (`kind = \"library\"`): its root is `src/lib.act`, which opens the modules the library exports, and it has no `main` verb.",
        ),
        "check" => Some(
            "usage: actus check [file.act] [--strict] [--offline] [--format <human|json>] [--stdin-path <path>]\n\nParse, resolve, and validate an Actus project without code generation.\n\nWith `--stdin-path <path>` standard input is read as the text of the `.act` file `<path>` instead of the file on disk, for a file that is not saved yet; without a file argument `<path>` is the input. Nothing is written to disk, and `Actus.toml` and `Actus.lock` are still read from disk.\n\nWith `--offline` no registry package is downloaded: a package that is not in the cache is an error.\n\nWith `--format json` the result is one JSON document on standard output and nothing on standard error; the exit status is unchanged.",
        ),
        "fix" => Some(
            "usage: actus fix [file.act] [--strict] [--dry-run] [--format <human|json>]\n\nCheck an Actus project the way `actus check` does and apply the `safe` fixes of its diagnostics, round after round, until none is left. A fix that changes behavior (`review`) is listed and never applied. A fix may edit several places of a program; its edits are applied together or not at all.\n\nThe rounds work on copies in memory. When they end, every changed `.act` source of the project is written once, through a temporary file in its directory that replaces it. `Actus.toml`, `Actus.lock`, files outside the project directory, and the sources of the standard library and of dependencies recorded in `Actus.lock` are never written; a safe fix in such a source is listed with its file.\n\nWith `--dry-run` nothing is written: the command prints a unified diff of every file that would change and the diagnostics that would remain.\n\nWith `--format json` the result is one JSON document on standard output and nothing on standard error.\n\nThe exit status is 0 when no diagnostic remains after the fixes (or would, with `--dry-run`), 1 when one remains, and 2 for a usage error.",
        ),
        "parse" => Some("usage: actus parse <file.act>\n\nParse a source file and print its AST."),
        "build" => Some(
            "usage: actus build [file.act] [--strict] [--offline] [--release|--profile <name>] [--backend cranelift|llvm] [--emit obj|exe] [-o <output>]\n\nBuild an Actus source file or the project entry from Actus.toml.\n\nLLVM is the default backend. Use --backend cranelift for the explicit compatibility backend; the selected backend must be compiled into this actus binary and supported by the target. The compiler never silently falls back between backends.\n\nWith `--offline` no registry package is downloaded: a package that is not in the cache is an error.",
        ),
        "run" => Some(
            "usage: actus run [file.act] [--offline] [--release|--profile <name>] [--backend cranelift|llvm] [-- program-args...]\n\nBuild and execute an Actus program once. A library (`kind = \"library\"`) has no main verb and is refused.\n\nLLVM is the default backend. Use --backend cranelift for the explicit compatibility backend; an unavailable backend is an error, not a fallback.\n\nWith `--offline` no registry package is downloaded: a package that is not in the cache is an error.",
        ),
        "watch" => Some(
            "usage: actus watch [file.act] [--once|--build] [--interval <ms>] [--release|--profile <name>]\n\nCheck an Actus project after source changes.",
        ),
        "test" => Some(
            "usage: actus test [FILTER] [--module PATH] [--file PATH] [--exact] [--list] [--test-threads N] [--strict] [--offline] [--release|--profile <name>]\n\nCollect and run Actus meta tests. FILTER, --module, and --file select tests by substring; --exact requires exact matches. --file matches the path of a test file from the project root; a path on disk may also be written with `./` or as an absolute path, and a --file that selects no test file is an error that says whether the path does not exist, is outside the project or is not a test file. --list prints selected tests without executing them, and --test-threads controls bounded parallel execution while preserving output order. --release and --profile <name> build every test executable with that profile, as for `actus build`; without an option the profile is the manifest `[build] profile`, debug when it names none, and the run header names any other profile.\n\nWith `--offline` no registry package is downloaded: a package that is not in the cache is an error.\n\nSet ACTUS_TEST_TIMEOUT_SECONDS to override the per-test process timeout; the default is 30 seconds.",
        ),
        "conformance" => Some(
            "usage: actus conformance [--strict]\n\nReport source structure and size conformance across the repository.",
        ),
        "fmt" => Some(
            "usage: actus fmt [path] [--check]\n\nFormat Actus source files with canonical rules.",
        ),
        "lsp" => Some("usage: actus lsp\n\nServe the Language Server Protocol over stdio."),
        "mcp" => Some(
            "usage: actus mcp [--root <dir>]\n\nServe the Model Context Protocol over stdio, so an agent can ask the compiler about a project. The server reads only below its root: the directory of `--root`, or the directory it is started in. A client that cannot set the working directory passes the project with `--root`, for example `--root ${workspaceFolder}` in VS Code or Cursor. It offers seven tools: `check`, `explain`, `binding_state` and `signature` for the project, and `package_search` and `package_info` for the package catalog of the default registry, which they read over the network; all six are read-only. The seventh, `package_add`, adds a dependency to `Actus.toml` and `Actus.lock` as `actus add` does, and only when the effects of the version are accepted by name; it is the one tool that writes, and the client asks the person to confirm each call. No tool runs a program.\n\nMessages are one JSON-RPC message per line on standard input and standard output; nothing else is written to standard output.",
        ),
        "lock" | "add" | "vendor" | "publish" | "login" | "logout" | "whoami" | "search"
        | "info" | "yank" => package_command_help_text(command),
        "explain" => Some(
            "usage: actus explain <E####> [--format <human|json>]\n\nPrint the catalog entry of a diagnostic code: what the code means, programs that trigger it and the fix. The catalog is part of this binary, so the command works offline and matches this compiler.\n\nWith `--format json` the entry is one JSON document on standard output with the fields `schema_version`, `command`, `code`, `title` and `markdown` (the entry text unchanged). An argument that is not a code, a code without an entry and a usage error exit with status 2 and plain text on standard error.",
        ),
        "version" => Some(
            "usage: actus --version [--format <human|json>]\n\nPrint compiler and toolchain identity.",
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{command_help_text, run_with_args, usage_text};

    #[test]
    fn top_level_help_returns_success() {
        assert_eq!(run_with_args(vec!["--help".to_owned()].into_iter()), 0);
        assert_eq!(run_with_args(vec!["-h".to_owned()].into_iter()), 0);
    }

    #[test]
    fn every_command_has_help_text() {
        for command in [
            "new",
            "init",
            "check",
            "parse",
            "build",
            "run",
            "watch",
            "test",
            "conformance",
            "fix",
            "fmt",
            "lsp",
            "mcp",
            "lock",
            "publish",
            "login",
            "logout",
            "whoami",
            "search",
            "info",
            "yank",
            "version",
            "explain",
        ] {
            assert!(command_help_text(command).is_some(), "missing help for {command}");
        }
        let help = usage_text();
        assert!(help.contains("Commands:"));
        assert!(help.contains("build    Compile"));
        assert!(help.contains("watch    Re-check"));
        assert!(command_help_text("check").unwrap().contains("--strict"));
        let build_help = command_help_text("build").unwrap();
        assert!(build_help.contains("--strict"));
        assert!(build_help.contains("LLVM is the default backend"));
        assert!(build_help.contains("never silently falls back"));
        let run_help = command_help_text("run").unwrap();
        assert!(run_help.contains("LLVM is the default backend"));
        assert!(run_help.contains("an unavailable backend is an error"));
        assert!(command_help_text("test").unwrap().contains("--strict"));
    }

    #[test]
    fn subcommand_help_returns_success() {
        assert_eq!(run_with_args(vec!["build".to_owned(), "--help".to_owned()].into_iter()), 0);
    }
}
