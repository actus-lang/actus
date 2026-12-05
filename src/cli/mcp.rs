use crate::cli::terminal_output::errln;

/// `actus mcp`: serves the Model Context Protocol on standard input and
/// output, rooted at the current directory.
pub(super) fn mcp_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    if let Some(argument) = arguments.next() {
        if super::input::is_option_like(&argument) {
            errln!("error: {}", super::input::argument_error("mcp", &argument));
            return 2;
        }
        errln!("error: `actus mcp` does not accept arguments");
        return 2;
    }
    let root = match std::env::current_dir() {
        Ok(root) => root,
        Err(error) => {
            errln!("error: cannot read the current directory: {error}");
            return 1;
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
