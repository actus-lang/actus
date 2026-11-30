//! Concurrency and fail-closed regression tests for the process-global
//! directory table (BUG-0159).

use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::super::contract::ABI_STATUS_FAILURE;
use super::super::path::ActusPath;
use super::super::types::{ActusBuffer, ActusMetadata};
use super::directory::{
    actus_directory_close, actus_directory_next, actus_directory_next_entry, actus_directory_open,
    directories,
};

const WORKER_THREADS: usize = 8;
const ROUNDS_PER_THREAD: usize = 50;
const POISONED_CHILD_TEST: &str =
    "runtime::fs::directory_concurrency_tests::poisoned_table_child_checks";

fn open_directory(path: &Path) -> i32 {
    let mut bytes = path.as_os_str().as_bytes().to_vec();
    let length = bytes.len();
    bytes.push(0);
    let mut buffer =
        ActusBuffer { data: bytes.as_mut_ptr(), length: bytes.len(), capacity: bytes.capacity() };
    let length = i32::try_from(length).expect("temporary path should fit ABI");
    let descriptor =
        ActusPath { storage: &mut buffer, platform: 0, length, capacity: length, terminated: 1 };
    unsafe { actus_directory_open(&descriptor) }
}

fn read_status(handle: i32) -> (i32, ActusMetadata) {
    let mut bytes = vec![0u8; 4096];
    let mut buffer = ActusBuffer { data: bytes.as_mut_ptr(), length: 0, capacity: bytes.len() };
    // SAFETY: `ActusMetadata` is a plain C struct of integers; all-zero is valid.
    let mut metadata: ActusMetadata = unsafe { std::mem::zeroed() };
    let status = unsafe { actus_directory_next_entry(handle, &mut buffer, &mut metadata) };
    (status, metadata)
}

fn unique_root(label: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("actus-directory-{label}-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("temporary directory should be created");
    root
}

/// Concurrent open, read and close on distinct directories give every thread
/// its own handle, its own entries and exactly one successful close.
/// BUG-0159
#[test]
fn concurrent_open_read_close_keeps_every_handle_independent() {
    let workers = (0..WORKER_THREADS)
        .map(|worker| {
            std::thread::spawn(move || {
                let root = unique_root(&format!("concurrent-{worker}"));
                let name = format!("entry-{worker}");
                std::fs::write(root.join(&name), name.as_bytes()).expect("entry should be created");
                let mut handles = Vec::new();
                for _ in 0..ROUNDS_PER_THREAD {
                    let handle = open_directory(&root);
                    assert!(handle > 0);
                    assert_eq!(read_status(handle).0, 0);
                    assert_eq!(read_status(handle).0, -2);
                    assert_eq!(unsafe { actus_directory_close(handle) }, 0);
                    assert_eq!(unsafe { actus_directory_close(handle) }, ABI_STATUS_FAILURE);
                    handles.push(handle);
                }
                std::fs::remove_file(root.join(&name)).expect("entry should be removed");
                std::fs::remove_dir(root).expect("temporary directory should be removed");
                handles
            })
        })
        .collect::<Vec<_>>();
    let mut all = Vec::new();
    for worker in workers {
        all.extend(worker.join().expect("worker should not panic"));
    }
    let count = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), count, "no handle may be issued twice");
}

/// A poisoned directory table fails closed. Poisoning is global to the
/// process, so the check runs in a child process that re-invokes this test
/// binary on the ignored child test; the other tests never see a poisoned lock.
/// BUG-0159
#[test]
fn directory_calls_fail_closed_on_a_poisoned_table() {
    let output = std::process::Command::new(std::env::current_exe().expect("test binary path"))
        .args(["--ignored", "--exact", POISONED_CHILD_TEST, "--test-threads=1"])
        .output()
        .expect("child test process should start");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "child failed: {stdout}");
    assert!(stdout.contains("1 passed"), "child did not run: {stdout}");
}

/// Child half of `directory_calls_fail_closed_on_a_poisoned_table`; it poisons
/// the process-global table and is only meaningful in its own process.
#[test]
#[ignore = "poisons the global directory table; run only by the parent test in a child process"]
fn poisoned_table_child_checks() {
    let root = unique_root("poisoned");
    let handle = open_directory(&root);
    assert!(handle > 0);
    let poisoner = std::thread::spawn(|| {
        let _guard = directories().lock().expect("directory table should lock");
        panic!("deliberate panic while holding the directory table lock");
    });
    assert!(poisoner.join().is_err());
    assert_eq!(open_directory(&root), ABI_STATUS_FAILURE);
    assert_eq!(read_status(handle).0, ABI_STATUS_FAILURE);
    let mut output = ActusBuffer { data: std::ptr::null_mut(), length: 0, capacity: 0 };
    assert_eq!(unsafe { actus_directory_next(handle, &mut output) }, ABI_STATUS_FAILURE);
    assert_eq!(unsafe { actus_directory_close(handle) }, ABI_STATUS_FAILURE);
    std::fs::remove_dir(root).expect("temporary directory should be removed");
}
