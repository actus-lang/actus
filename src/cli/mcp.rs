use std::path::PathBuf;

use crate::cli::terminal_output::errln;

/// `actus mcp [--root <dir>]`: serves the Model Context Protocol on standard
/// input and output, rooted at `<dir>` or else at the current directory.
pub(super) fn mcp_command(arguments: impl Iterator<Item = String>) -> i32 {
    let root = match server_root(arguments) {
        Ok(root) => root,
        Err(message) => {
            errln!("error: {message}");
            return 2;
        }
    };
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    match crate::mcp::serve_with_policy(
        &root,
        super::load_policy::require_cached_only(),
        stdin.lock(),
        stdout.lock(),
    ) {
        Ok(()) => 0,
        // The client closing the connection is how a session ends.
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {
            super::terminal_output::CLOSED_STREAM_STATUS
        }
        Err(error) => {
            errln!("error: mcp server failed: {error}");
            1
        }
    }
}

/// REQ-CLI-0024: the root of the server, the directory of `--root` when it is
/// given and else the current directory. `--root` names an existing
/// directory; a relative path is relative to the current directory. It is
/// given at most once, and `actus mcp` takes no other argument.
fn server_root(mut arguments: impl Iterator<Item = String>) -> Result<PathBuf, String> {
    let mut root = None;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--root" if root.is_some() => return Err("duplicate `--root` option".to_owned()),
            "--root" => {
                root = Some(arguments.next().ok_or("missing value after `--root`")?);
            }
            _ => return Err(super::input::argument_error("mcp", &argument)),
        }
    }
    let Some(root) = root else {
        return std::env::current_dir()
            .map_err(|error| format!("cannot read the current directory: {error}"));
    };
    if !std::path::Path::new(&root).is_dir() {
        return Err(format!("`--root {root}` is not a directory that exists"));
    }
    Ok(PathBuf::from(root))
}
