use std::fs;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(unix)]
use std::thread;
#[cfg(unix)]
use std::time::{SystemTime, UNIX_EPOCH};

use actus::cli::run_with_args;
#[cfg(unix)]
use actus::runtime::{
    ActusBuffer, ActusMetadata, ActusPath, actus_file_metadata_path,
    actus_file_publish_coordinated_path,
};
use actus::runtime::{
    actus_file_close, actus_file_flush, actus_file_open, actus_file_read, actus_file_write,
};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(unix)]
struct NativePath {
    path: ActusPath,
    buffer: Box<ActusBuffer>,
    storage: Box<[u8]>,
}

#[cfg(unix)]
fn native_path(path: &Path) -> NativePath {
    use std::os::unix::ffi::OsStrExt;
    let mut storage = path.as_os_str().as_bytes().to_vec();
    storage.push(0);
    let mut storage = storage.into_boxed_slice();
    let length = storage.len() - 1;
    let data = storage.as_mut_ptr();
    let capacity = storage.len();
    let mut buffer = Box::new(ActusBuffer { data, length: capacity, capacity });
    let path = ActusPath {
        storage: &mut *buffer,
        platform: 0,
        length: i32::try_from(length).expect("test path length fits ActusPath"),
        capacity: i32::try_from(capacity).expect("test path capacity fits ActusPath"),
        terminated: 1,
    };
    NativePath { path, buffer, storage }
}

#[cfg(unix)]
fn empty_metadata() -> ActusMetadata {
    ActusMetadata {
        size: 0,
        is_file: 0,
        is_dir: 0,
        readonly: 0,
        is_symlink: 0,
        modified_seconds: 0,
        modified_status: 0,
        accessed_seconds: 0,
        accessed_status: 0,
        created_seconds: 0,
        created_status: 0,
        identity_primary: 0,
        identity_secondary: 0,
        identity_kind: 0,
        identity_status: 0,
    }
}

#[cfg(unix)]
fn copy_metadata(metadata: &ActusMetadata) -> ActusMetadata {
    ActusMetadata {
        size: metadata.size,
        is_file: metadata.is_file,
        is_dir: metadata.is_dir,
        readonly: metadata.readonly,
        is_symlink: metadata.is_symlink,
        modified_seconds: metadata.modified_seconds,
        modified_status: metadata.modified_status,
        accessed_seconds: metadata.accessed_seconds,
        accessed_status: metadata.accessed_status,
        created_seconds: metadata.created_seconds,
        created_status: metadata.created_status,
        identity_primary: metadata.identity_primary,
        identity_secondary: metadata.identity_secondary,
        identity_kind: metadata.identity_kind,
        identity_status: metadata.identity_status,
    }
}

#[cfg(unix)]
fn concurrent_publish_statuses(root: &Path, destination_exists: bool) -> Vec<i32> {
    let lock_path = root.join("publish.lock");
    let destination = root.join("destination.bin");
    let first_staging = root.join("first.stage");
    let second_staging = root.join("second.stage");
    fs::write(&first_staging, b"first").expect("write first staging file");
    fs::write(&second_staging, b"second").expect("write second staging file");
    if destination_exists {
        fs::write(&destination, b"base").expect("write destination file");
    }

    let destination_view = native_path(&destination);
    let mut expected = empty_metadata();
    let metadata_status = if destination_exists {
        unsafe { actus_file_metadata_path(&destination_view.path, &mut expected) }
    } else {
        expected.identity_kind = 0;
        0
    };
    assert_eq!(metadata_status, 0);
    drop(destination_view);

    let spawn_writer = |staging: PathBuf, expected: ActusMetadata| {
        let lock_path = lock_path.clone();
        let destination = destination.clone();
        thread::spawn(move || {
            let lock_view = native_path(&lock_path);
            let staging_view = native_path(&staging);
            let destination_view = native_path(&destination);
            let status = unsafe {
                actus_file_publish_coordinated_path(
                    &lock_view.path,
                    &staging_view.path,
                    &destination_view.path,
                    &expected,
                )
            };
            let _ = (&lock_view.buffer, &lock_view.storage);
            let _ = (&staging_view.buffer, &staging_view.storage);
            let _ = (&destination_view.buffer, &destination_view.storage);
            status
        })
    };
    let first = spawn_writer(first_staging, copy_metadata(&expected));
    let second = spawn_writer(second_staging, copy_metadata(&expected));
    let mut statuses = [
        first.join().expect("first coordinator writer must join"),
        second.join().expect("second coordinator writer must join"),
    ];
    statuses.sort_unstable();
    statuses.to_vec()
}

fn copy_library(root: &Path, files: &[(&str, String)]) {
    for (relative, source) in files {
        let destination = root.join("src").join(relative);
        fs::create_dir_all(destination.parent().expect("library parent"))
            .expect("create library directory");
        fs::write(destination, source).expect("write library source");
    }
}

fn library_file(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("library/std/src").join(relative);
    fs::read_to_string(path).expect("standard library source should exist")
}

#[cfg(unix)]
fn path_literal(path: &Path) -> String {
    let mut source = path
        .to_string_lossy()
        .bytes()
        .map(|byte| format!("append(ins raw, {});", byte))
        .collect::<Vec<_>>()
        .join(" ");
    source.push_str(" append(ins raw, 0);");
    source.push_str(" erg path = make_path(raw: dat raw);");
    source
}

#[cfg(windows)]
fn path_literal(path: &Path) -> String {
    let mut source = path
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_ne_bytes)
        .map(|byte| format!("append(ins raw, {});", byte))
        .collect::<Vec<_>>()
        .join(" ");
    source.push_str(" append(ins raw, 0); append(ins raw, 0);");
    source.push_str(" erg path = make_path(raw: dat raw);");
    source
}

#[cfg(unix)]
fn path_constructor() -> &'static str {
    "path_from_posix"
}

#[cfg(windows)]
fn path_constructor() -> &'static str {
    "path_from_windows_utf16"
}

#[cfg(unix)]
fn fallback_path_fields() -> (&'static str, &'static str, &'static str) {
    ("Buffer[1]", "PathPlatform.Posix", "1")
}

#[cfg(windows)]
fn fallback_path_fields() -> (&'static str, &'static str, &'static str) {
    ("Buffer[2]", "PathPlatform.Windows", "2")
}

fn make_path_source() -> String {
    let (storage, platform, capacity) = fallback_path_fields();
    format!(
        "verb make_path(dat raw: Buffer) -> Path {{ erg fallback = Path {{ storage: {storage}, platform: {platform}, length: 0, capacity: {capacity}, terminated: 1, }}; erg result = {}(storage: dat raw); return case dat result {{ Result.Ok(value) => value, Result.Err(_) => fallback, }}; }}",
        path_constructor(),
    )
}

fn path_literal_for(path: &Path, binding: &str) -> String {
    let raw_binding = format!("{binding}_raw");
    path_literal(path).replace("raw,", &format!("{raw_binding},")).replace(
        "erg path = make_path(raw: dat raw);",
        &format!("erg {binding} = make_path(raw: dat {raw_binding});"),
    )
}

fn prepare_source(source: &str) -> String {
    let source = source
        .replace("erg path = Buffer[0];", "erg raw = Buffer[0];")
        .replace("erg renamed = Buffer[0];", "erg renamed_raw = Buffer[0];")
        .replace("erg source = Buffer[0];", "erg source_raw = Buffer[0];")
        .replace("import io; import fs;", "import { open io, open path, open fs };")
        .replace("import io; import path; import fs;", "import { open io, open path, open fs };");
    format!("{source}\n{}", make_path_source())
}

fn copy_std_library(root: &Path) {
    let relative_files = [
        ("lib.act", library_file("lib.act")),
        ("io/io.act", library_file("io/io.act")),
        ("io/error.act", library_file("io/error.act")),
        ("io/reader.act", library_file("io/reader.act")),
        ("io/writer.act", library_file("io/writer.act")),
        ("io/stdin.act", library_file("io/stdin.act")),
        ("io/read.act", library_file("io/read.act")),
        ("io/write.act", library_file("io/write.act")),
        ("io/buffered.act", library_file("io/buffered.act")),
        ("io/cursor.act", library_file("io/cursor.act")),
        ("io/copy.act", library_file("io/copy.act")),
        ("fs/fs.act", library_file("fs/fs.act")),
        ("fs/directory.act", library_file("fs/directory.act")),
        ("fs/file.act", library_file("fs/file.act")),
        ("fs/metadata.act", library_file("fs/metadata.act")),
        ("fs/locking.act", library_file("fs/locking.act")),
        ("fs/links.act", library_file("fs/links.act")),
        ("fs/operations.act", library_file("fs/operations.act")),
        ("fs/seek.act", library_file("fs/seek.act")),
        ("fs/options.act", library_file("fs/options.act")),
        ("fs/permissions.act", library_file("fs/permissions.act")),
        ("fs/publication.act", library_file("fs/publication.act")),
        ("fs/temporary.act", library_file("fs/temporary.act")),
        ("fs/walk.act", library_file("fs/walk.act")),
        ("path/path.act", library_file("path/path.act")),
        ("path/types.act", library_file("path/types.act")),
        ("path/storage.act", library_file("path/storage.act")),
        ("path/error.act", library_file("path/error.act")),
        ("path/components.act", library_file("path/components.act")),
        ("path/posix.act", library_file("path/posix.act")),
        ("path/windows.act", library_file("path/windows.act")),
        ("path/predicates.act", library_file("path/predicates.act")),
        ("path/normalize.act", library_file("path/normalize.act")),
        ("path/builders.act", library_file("path/builders.act")),
    ];
    copy_library(root, &relative_files);
}

fn write_fixture(root: &Path, name: &str, source: &str) -> (PathBuf, PathBuf) {
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("create fixture root");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"fs-fixture\"\nversion = \"0.1.0\"\nsource_root = \"src\"\n",
    )
    .expect("write fixture manifest");
    copy_std_library(root);
    let input = source_root.join(name);
    fs::write(&input, prepare_source(source)).expect("write Actus fixture");
    (input, root.join("fixture"))
}

fn build_and_run(input: &Path, output: &Path) {
    let status = run_with_args(
        [
            "build",
            input.to_str().expect("fixture path"),
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path"),
        ]
        .into_iter()
        .map(str::to_owned),
    );
    assert_eq!(status, 0);
    let execution = std::process::Command::new(output).status().expect("run fs fixture");
    assert_eq!(execution.code(), Some(0));
}

#[test]
fn std_fs_api_builds_with_reader_writer_and_drop_contracts() {
    let root = std::env::temp_dir().join(format!("actus-fs-{}", unique_suffix()));
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("create fixture root");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"fs-fixture\"\nversion = \"0.1.0\"\nsource_root = \"src\"\n",
    )
    .expect("write fixture manifest");
    copy_std_library(&root);
    let data_path = root.join("roundtrip.bin");
    let path = path_literal(&data_path);
    let source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb round_trip() -> Result[Int, IoError] {{ erg path = Buffer[0]; {path} erg payload = Buffer[0]; append(ins payload, 65); append(ins payload, 66); erg created_result = file_create(path: abs path); case dat created_result {{ Result.Ok(created) => {{ erg file: File = created; write(self: ins file, buffer: abs payload)?; flush(self: ins file)?; }}, Result.Err(_) => {{ return Result[Int, IoError].Ok(0); }}, }}; erg reopened_result = file_open(path: abs path); case dat reopened_result {{ Result.Ok(reopened) => {{ erg file: File = reopened; erg destination = Buffer[128]; erg read_result = read(self: ins file, buffer: ins destination); return case dat read_result {{ Result.Ok(count) => Result[Int, IoError].Ok(count), Result.Err(_) => Result[Int, IoError].Ok(0), }}; }}, Result.Err(_) => {{ return Result[Int, IoError].Ok(0); }}, }}; return Result[Int, IoError].Ok(0); }} meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg outcome = round_trip(); case dat outcome {{ Result.Ok(_) => {{}}, Result.Err(_) => {{ return 1; }}, }}; return 0; }}"
    );
    let input = source_root.join("main.act");
    fs::write(&input, prepare_source(&source)).expect("write Actus fixture");
    let output = root.join("fixture");
    let status = run_with_args(
        [
            "build",
            input.to_str().expect("fixture path"),
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path"),
        ]
        .into_iter()
        .map(str::to_owned),
    );
    assert_eq!(status, 0);
    let execution = std::process::Command::new(&output).status().expect("run fs fixture");
    assert_eq!(execution.code(), Some(0));
    assert_eq!(fs::read(&data_path).expect("read round-trip file"), b"AB");
    fs::remove_dir_all(root).expect("remove fixture root");
}

#[test]
fn std_fs_seek_reads_from_start_after_writing() {
    let root = std::env::temp_dir().join(format!("actus-fs-seek-{}", unique_suffix()));
    let data_path = root.join("seek.bin");
    let path = path_literal(&data_path);
    let source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb seek_round_trip() -> Result[Int, IoError] {{ erg path = Buffer[0]; {path} erg payload = Buffer[0]; append(ins payload, 65); append(ins payload, 66); erg created = file_create(path: abs path); case dat created {{ Result.Ok(value) => {{ erg file: File = value; erg written = write(self: ins file, buffer: abs payload); case dat written {{ Result.Ok(_) => 0, Result.Err(error) => {{ return Result[Int, IoError].Err(error); }}, }}; erg origin = SeekFrom.Start(0); erg moved = seek(self: ins file, from: dat origin); case dat moved {{ Result.Ok(_) => 0, Result.Err(error) => {{ return Result[Int, IoError].Err(error); }}, }}; erg destination = Buffer[0]; erg capacity = 2; reserve(buffer: ins destination, capacity: capacity)?; erg result = read(self: ins file, buffer: ins destination); case dat result {{ Result.Ok(count) => {{ return Result[Int, IoError].Ok(count); }}, Result.Err(error) => {{ return Result[Int, IoError].Err(error); }}, }}; }}, Result.Err(error) => {{ return Result[Int, IoError].Err(error); }}, }}; return Result[Int, IoError].Err(IoError.Failed); }} meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg result = seek_round_trip(); return case dat result {{ Result.Ok(count) => case count {{ 2 => 0, _ => 1, }}, Result.Err(_) => 99, }}; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &source);
    build_and_run(&input, &output);
    assert_eq!(fs::read(&data_path).expect("read seek fixture"), b"AB");
    fs::remove_dir_all(root).expect("remove seek fixture");
}

#[test]
fn std_fs_open_options_append_preserves_existing_bytes() {
    let root = std::env::temp_dir().join(format!("actus-fs-append-{}", unique_suffix()));
    let data_path = root.join("append.bin");
    let path = path_literal(&data_path);
    let source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb append_round_trip() -> Result[Int, IoError] {{ erg path = Buffer[0]; {path} erg first = Buffer[0]; append(ins first, 65); erg created = file_create(path: abs path); case dat created {{ Result.Ok(value) => {{ erg file: File = value; erg written = write(self: ins file, buffer: abs first); case dat written {{ Result.Ok(_) => 0, Result.Err(error) => {{ return Result[Int, IoError].Err(error); }}, }}; }}, Result.Err(error) => {{ return Result[Int, IoError].Err(error); }}, }}; erg empty = options_new(); erg writable = options_write(dat empty); erg appendable = options_append(dat writable); erg opened = options_open(options: dat appendable, path: abs path); case dat opened {{ Result.Ok(value) => {{ erg file: File = value; erg second = Buffer[0]; append(ins second, 66); erg written = write(self: ins file, buffer: abs second); case dat written {{ Result.Ok(_) => 0, Result.Err(error) => {{ return Result[Int, IoError].Err(error); }}, }}; }}, Result.Err(error) => {{ return Result[Int, IoError].Err(error); }}, }}; return Ok(2); }} meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg result = append_round_trip(); return case dat result {{ Result.Ok(count) => case count {{ 2 => 0, _ => 1, }}, Result.Err(_) => 1, }}; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &source);
    build_and_run(&input, &output);
    assert_eq!(fs::read(&data_path).expect("read append fixture"), b"AB");
    fs::remove_dir_all(root).expect("remove append fixture");
}

#[test]
fn std_fs_metadata_reports_file_size_and_kind() {
    let root = std::env::temp_dir().join(format!("actus-fs-metadata-{}", unique_suffix()));
    let data_path = root.join("metadata.bin");
    fs::create_dir_all(&root).expect("create metadata fixture");
    fs::write(&data_path, b"AB").expect("write metadata fixture");
    let path = path_literal(&data_path);
    let source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg path = Buffer[0]; {path} erg result = metadata(path: abs path); return case dat result {{ Result.Ok(value) => {{ erg info: Metadata = value; return case info.size {{ 2 => case info.is_file {{ 1 => case info.is_dir {{ 0 => 0, _ => 1, }}, _ => 1, }}, _ => 1, }}; }}, Result.Err(_) => 2, }}; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &source);
    build_and_run(&input, &output);
    let metadata = fs::metadata(&data_path).expect("read metadata fixture");
    assert_eq!(metadata.len(), 2);
    assert!(metadata.is_file());
    fs::remove_dir_all(root).expect("remove metadata fixture");
}

#[test]
fn std_fs_rename_and_remove_file_execute_natively() {
    let root = std::env::temp_dir().join(format!("actus-fs-rename-{}", unique_suffix()));
    let source_path = root.join("before.bin");
    let renamed_path = root.join("after.bin");
    let source_literal = path_literal_for(&source_path, "source");
    let renamed_literal = path_literal_for(&renamed_path, "renamed");
    fs::create_dir_all(&root).expect("create rename fixture");
    fs::write(&source_path, b"A").expect("write rename source");
    let rename_source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg renamed = Buffer[0]; {renamed_literal} erg source = Buffer[0]; {source_literal} erg moved = rename(from: abs source, to: abs renamed); return case dat moved {{ Result.Ok(_) => 0, Result.Err(_) => 1, }}; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &rename_source);
    build_and_run(&input, &output);
    assert!(!source_path.exists());
    assert!(renamed_path.exists());

    let remove_source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg renamed = Buffer[0]; {renamed_literal} erg removed = remove_file(path: abs renamed); return case dat removed {{ Result.Ok(_) => 0, Result.Err(_) => 1, }}; }}"
    );
    fs::write(&input, prepare_source(&remove_source)).expect("write remove fixture");
    build_and_run(&input, &output);
    assert!(!renamed_path.exists());
    fs::remove_dir_all(root).expect("remove rename fixture");
}

#[test]
fn std_fs_one_shot_write_and_read_to_string_execute_natively() {
    let root = std::env::temp_dir().join(format!("actus-fs-one-shot-{}", unique_suffix()));
    let data_path = root.join("one-shot.bin");
    let path = path_literal(&data_path);
    let source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg path = Buffer[0]; {path} erg contents = Buffer[0]; append(ins contents, 88); append(ins contents, 89); erg written = write_file(path: abs path, contents: abs contents); return case dat written {{ Result.Ok(_) => {{ erg loaded = read_to_string(path: abs path); return case dat loaded {{ Result.Ok(_) => 0, Result.Err(_) => 2, }}; }}, Result.Err(_) => 1, }}; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &source);
    build_and_run(&input, &output);
    assert_eq!(fs::read(&data_path).expect("read one-shot fixture"), b"XY");
    fs::remove_dir_all(root).expect("remove one-shot fixture");
}

#[test]
fn std_fs_atomic_write_publishes_after_staging_flush() {
    let root = std::env::temp_dir().join(format!("actus-fs-atomic-{}", unique_suffix()));
    let data_path = root.join("atomic.bin");
    let staging_path = root.join("atomic.bin.tmp");
    let data_literal = path_literal_for(&data_path, "data");
    let staging_literal = path_literal_for(&staging_path, "staging");
    let source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg data_raw = Buffer[0]; {data_literal} erg staging_raw = Buffer[0]; {staging_literal} erg contents = Buffer[0]; append(ins contents, 65); append(ins contents, 66); erg result = write_file_atomic(path: abs data, staging: dat staging, contents: abs contents); return case dat result {{ Result.Ok(count) => case count {{ 2 => 0, _ => 1, }}, Result.Err(_) => 2, }}; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &source);
    build_and_run(&input, &output);
    assert_eq!(fs::read(&data_path).expect("read atomic fixture"), b"AB");
    assert!(!staging_path.exists());
    fs::remove_dir_all(root).expect("remove atomic fixture");
}

#[test]
fn std_fs_atomic_write_removes_staging_after_failed_publication() {
    let root = std::env::temp_dir().join(format!("actus-fs-atomic-failure-{}", unique_suffix()));
    let data_path = root.join("atomic-target");
    let staging_path = root.join("atomic-target.tmp");
    fs::create_dir_all(&data_path).expect("create non-file publication target");
    let data_literal = path_literal_for(&data_path, "data");
    let staging_literal = path_literal_for(&staging_path, "staging");
    let source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg data_raw = Buffer[0]; {data_literal} erg staging_raw = Buffer[0]; {staging_literal} erg contents = Buffer[0]; append(ins contents, 65); erg result = write_file_atomic(path: abs data, staging: dat staging, contents: abs contents); return case dat result {{ Result.Ok(_) => 1, Result.Err(_) => 0, }}; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &source);
    build_and_run(&input, &output);
    assert!(data_path.is_dir());
    assert!(!staging_path.exists());
    fs::remove_dir_all(root).expect("remove failed atomic fixture");
}

#[test]
fn std_fs_round_trips_a_large_position_independent_payload() {
    let root = std::env::temp_dir().join(format!("actus-fs-large-payload-{}", unique_suffix()));
    let data_path = root.join("large.bin");
    let path = path_literal(&data_path);
    let source = format!(
        "import io; import fs; verb fill(ins buffer: Buffer) {{ erg index: u32 = 0u32; loop {{ if index >= 4096u32 {{ break; }} append(ins buffer, 65u8); index += 1u32; }} }} meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg path = Buffer[0]; {path} erg contents = Buffer[0]; erg capacity: Int = 4116; erg reserved = reserve(buffer: ins contents, capacity: erg capacity); case dat reserved {{ Result.Ok(_) => {{}}, Result.Err(_) => {{ return 3; }}, }}; fill(buffer: ins contents); erg written = write_file(path: abs path, contents: abs contents); return case dat written {{ Result.Ok(count) => case count {{ 4096 => 0, _ => 1, }}, Result.Err(_) => 2, }}; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &source);
    build_and_run(&input, &output);
    assert_eq!(fs::read(&data_path).expect("read large payload fixture").len(), 4096);
    fs::remove_dir_all(root).expect("remove large payload fixture");
}

#[test]
fn std_fs_read_to_bytes_and_rejects_invalid_utf8() {
    let root = std::env::temp_dir().join(format!("actus-fs-bytes-{}", unique_suffix()));
    let data_path = root.join("bytes.bin");
    let path = path_literal(&data_path);
    let source = format!(
        "import io; import fs; meta effect(\"filesystem\", \"blocking\") verb main() -> Int {{ erg path = Buffer[0]; {path} erg contents = Buffer[0]; append(ins contents, 255); erg written = write_file(path: abs path, contents: abs contents); case dat written {{ Result.Ok(_) => {{}}, Result.Err(_) => {{ return 2; }}, }}; erg bytes = read_to_bytes(path: abs path); case dat bytes {{ Result.Ok(_) => {{ erg text = read_to_string(path: abs path); return case dat text {{ Result.Err(_) => 0, Result.Ok(_) => 1, }}; }}, Result.Err(_) => {{ return 1; }}, }}; return 1; }}"
    );
    let (input, output) = write_fixture(&root, "main.act", &source);
    build_and_run(&input, &output);
    assert_eq!(fs::read(&data_path).expect("read invalid UTF-8 fixture"), [255]);
    fs::remove_dir_all(root).expect("remove bytes fixture");
}

#[test]
fn runtime_file_bridge_round_trips_and_closes_handles() {
    let path = std::env::temp_dir().join(format!("actus-runtime-fs-{}.bin", unique_suffix()));
    let path_bytes = path.to_string_lossy().into_owned().into_bytes();
    let handle = unsafe { actus_file_open(path_bytes.as_ptr(), path_bytes.len(), 1) };
    assert!(handle >= 0);
    let payload = b"AB";
    let written = unsafe { actus_file_write(handle, payload.as_ptr(), payload.len()) };
    assert_eq!(written, 2);
    assert_eq!(actus_file_flush(handle), 0);
    assert_eq!(actus_file_close(handle), 0);

    let reopened = unsafe { actus_file_open(path_bytes.as_ptr(), path_bytes.len(), 0) };
    assert!(reopened >= 0);
    let mut destination = [0_u8; 2];
    let read = unsafe { actus_file_read(reopened, destination.as_mut_ptr(), destination.len()) };
    assert_eq!(read, 2);
    assert_eq!(&destination, payload);
    assert_eq!(actus_file_close(reopened), 0);
    fs::remove_file(path).expect("remove runtime fixture");
}

#[cfg(unix)]
#[test]
fn coordinator_serializes_concurrent_absent_and_changed_publishers() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after the Unix epoch")
        .as_nanos();
    let absent_root = std::env::temp_dir().join(format!("actus-coordinator-absent-{nonce}"));
    let changed_root = std::env::temp_dir().join(format!("actus-coordinator-changed-{nonce}"));
    fs::create_dir_all(&absent_root).expect("create absent coordinator root");
    fs::create_dir_all(&changed_root).expect("create changed coordinator root");

    assert_eq!(concurrent_publish_statuses(&absent_root, false), [-3, 0]);
    assert_eq!(concurrent_publish_statuses(&changed_root, true), [-3, 0]);

    fs::remove_dir_all(absent_root).expect("remove absent coordinator root");
    fs::remove_dir_all(changed_root).expect("remove changed coordinator root");
}
