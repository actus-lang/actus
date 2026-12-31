//! Writes a script that a test then runs.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Writes `text` to `path` as a file that can be run.
///
/// Another process writes it. A program that a test running in parallel starts holds, until it
/// runs, every file that this process has open for writing, and Linux refuses to run a file that is
/// open for writing ("Text file busy").
pub fn write_script(path: &Path, text: &str) {
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "write_script"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("start the shell that writes the script");
    let mut input = writer.stdin.take().expect("the input of the shell");
    input.write_all(text.as_bytes()).expect("hand the script over");
    drop(input);
    assert!(writer.wait().expect("the shell ends").success(), "write `{}`", path.display());
}
