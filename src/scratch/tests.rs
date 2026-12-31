use std::cell::Cell;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::interruption::{Arrival, is_answered, owned};
use super::{FileAccess, ScratchDirectory, replace_file};

fn entries(directory: &std::path::Path) -> Vec<PathBuf> {
    let read = fs::read_dir(directory).expect("the entries of a directory");
    read.map(|entry| entry.expect("an entry").path()).collect()
}

/// What a killed process left has the name of a directory to come: it is not used and not
/// changed.
///
/// REQ-CLI-0035
#[test]
fn a_directory_of_its_own_is_new() {
    let root = ScratchDirectory::new("actus-scratch-new").expect("a directory");
    let first = ScratchDirectory::next_to(&root, "own").expect("a directory");
    let name = first.file_name().expect("a name").to_string_lossy().into_owned();
    let (before, number) = name.rsplit_once('-').expect("a number");
    let number: usize = number.parse().expect("a number");
    let left: Vec<PathBuf> =
        (number + 1..number + 40).map(|next| root.join(format!("{before}-{next}"))).collect();
    for path in &left {
        fs::write(path, "left behind").expect("a file");
    }
    let second = ScratchDirectory::next_to(&root, "own").expect("a directory");
    assert!(!left.contains(&second.to_path_buf()), "{}", second.display());
    assert!(entries(&second).is_empty());
    for path in &left {
        assert_eq!(fs::read_to_string(path).expect("the file"), "left behind");
    }
}

/// A signal is judged by the moment it arrived, however late the command answers it: one that
/// arrived since the start of the program is the program's, and one before that or after the end is
/// not.
///
/// REQ-CLI-0038
#[test]
fn a_signal_belongs_to_the_program_that_ran_when_it_arrived() {
    let passed_on = Cell::new(0);
    let is_answered = |arrival| is_answered(arrival, &|_| passed_on.set(passed_on.get() + 1));
    let (before, at_the_start) = (Arrival::now(true), Cell::new(None));
    let started = owned().start_program(|| {
        at_the_start.set(Some(Arrival::now(true)));
        Command::new("rustc").arg("--version").stdout(Stdio::null()).spawn()
    });
    let mut program = started.expect("the program");
    let at_the_start = at_the_start.get().expect("the start");
    let (interrupt, request) = (Arrival::now(true), Arrival::now(false));

    assert!(is_answered(interrupt));
    assert_eq!(passed_on.get(), 0, "the terminal has given the interrupt to the program");
    assert!([request, at_the_start, before].into_iter().all(is_answered));
    assert_eq!(passed_on.get(), 3, "the program may not have got these");

    owned().forget_program();
    program.wait().expect("the end of the program");
    assert!([interrupt, request, at_the_start].into_iter().all(is_answered));
    assert!(![before, Arrival::now(true), Arrival::now(false)].into_iter().any(is_answered));
    assert_eq!(passed_on.get(), 3, "nothing is sent to a program that has ended");

    let failed = owned().start_program(|| Err(io::Error::other("no program")));
    assert!(failed.is_err());
    assert!(!is_answered(Arrival::now(false)), "the program has not started");
}

/// REQ-CLI-0035
#[test]
fn a_directory_goes_with_its_owner_unless_it_is_kept() {
    let root = ScratchDirectory::new("actus-scratch-owner").expect("a directory");
    let dropped = ScratchDirectory::next_to(&root, "own").expect("a directory");
    fs::create_dir_all(dropped.join("a/b")).expect("a tree");
    fs::write(dropped.join("a/b/c"), "text").expect("a file");
    drop(dropped);
    assert_eq!(entries(&root), Vec::<PathBuf>::new());
    let kept = ScratchDirectory::next_to(&root, "own").expect("a directory").keep();
    assert_eq!(entries(&root), vec![kept]);
}

/// REQ-CLI-0035
#[cfg(unix)]
#[test]
fn a_directory_is_private_and_goes_with_what_nobody_may_write() {
    use std::os::unix::fs::PermissionsExt;
    let own = ScratchDirectory::new("actus-scratch-private").expect("a directory");
    let path = own.to_path_buf();
    assert_eq!(fs::metadata(&path).expect("the directory").permissions().mode() & 0o777, 0o700);
    fs::create_dir(path.join("closed")).expect("a directory");
    fs::write(path.join("closed/file"), "text").expect("a file");
    fs::set_permissions(path.join("closed"), fs::Permissions::from_mode(0o500)).expect("closed");
    own.remove().expect("removed");
    assert!(!path.exists());
}

/// REQ-CLI-0036
#[test]
fn a_file_is_replaced_as_a_whole() {
    let root = ScratchDirectory::new("actus-scratch-replace").expect("a directory");
    let path = root.join("file");
    replace_file(&path, b"one", FileAccess::New).expect("a new file");
    replace_file(&path, b"two", FileAccess::AsBefore).expect("the file");
    assert_eq!(fs::read_to_string(&path).expect("the file"), "two");
    replace_file(&root.join("absent"), b"three", FileAccess::AsBefore).expect_err("no file before");
    assert_eq!(entries(&root), vec![path], "nothing else is left");
}

/// REQ-CLI-0036
#[cfg(unix)]
#[test]
fn a_replaced_file_has_the_access_that_is_asked_for() {
    use std::os::unix::fs::PermissionsExt;
    let root = ScratchDirectory::new("actus-scratch-access").expect("a directory");
    let path = root.join("file");
    let mode = || fs::metadata(&path).expect("the file").permissions().mode() & 0o777;
    replace_file(&path, b"one", FileAccess::UserOnly).expect("a new file");
    assert_eq!(mode(), 0o600);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).expect("the access");
    replace_file(&path, b"two", FileAccess::AsBefore).expect("the file");
    assert_eq!(mode(), 0o640);
}

#[cfg(unix)]
mod processes {
    use std::process::Command;

    use crate::scratch::{output_unless, output_up_to};

    fn shell(text: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", text]);
        command
    }

    /// REQ-CLI-0035
    #[test]
    fn a_process_reads_its_input_and_gives_its_output() {
        let read = output_up_to(&mut shell("cat; echo said >&2; exit 3"), b"given", 100);
        let read = read.expect("the output");
        assert_eq!(read.status.code(), Some(3));
        assert_eq!(
            (read.stdout.as_slice(), read.stderr.as_slice()),
            (&b"given"[..], &b"said\n"[..])
        );
    }

    /// A process that writes for ever ends when nobody reads any more.
    ///
    /// REQ-CLI-0035
    #[test]
    fn an_output_past_its_limit_ends_the_process() {
        let read = output_up_to(&mut shell("exec yes"), &[], 1000).expect("the output");
        assert_eq!(read.stdout.len(), 1000);
        assert!(!read.status.success());
    }

    /// REQ-CLI-0035
    #[test]
    fn a_canceled_process_is_ended() {
        let canceled = output_unless(&mut shell("exec sleep 1000"), || true).expect("the end");
        assert!(canceled.is_none());
        let finished = output_unless(&mut shell("echo done"), || false).expect("the output");
        assert_eq!(finished.expect("the output").stdout, b"done\n");
    }
}
