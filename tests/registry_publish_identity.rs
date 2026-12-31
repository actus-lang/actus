//! ADR-0139 rules R12 and R13 with canonical identities (2026-12-08): the
//! interface check of `actus publish --package` compares the declarations the
//! types of two versions resolve to, each version resolved with its own
//! dependencies. Registries are temporary directories read through `file://`.

#[path = "support/file_url.rs"]
mod file_url;
#[path = "support/publish_world.rs"]
mod publish_world;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use actus::packages::archive::create_package_archive;
use actus::packages::integrity::sha256_checksum;
use publish_world::{REPOSITORY, World, stderr};

/// The documentation every verb of a published package needs (E1840).
const DOC: &str = "\"\"\"Reads a participant.\n\nInputs: the participant is observed.\nOutputs: zero.\nErrors: none.\nSide effects: none.\n\"\"\"\n";

/// Writes the package `work/wire` at `version`: its manifest with the runtime
/// `std` and the `[dependencies]` lines given, the root that opens `wire` and
/// `parts`, the module `parts` whose facade opens the child module `frames`
/// with the struct `Frame`, and `wire` with the source given.
fn write_wire(world: &World, version: &str, dependencies: &str, wire: &str) {
    world.write_uncommitted(
        "pkg/Actus.toml",
        &format!(
            "[package]\nname = \"wire\"\nversion = \"{version}\"\nkind = \"library\"\nrepository = \"{REPOSITORY}\"\n\n[build]\nruntime = \"std\"\n\n[registries]\nlocal = \"{}\"\n\n[dependencies]\n{dependencies}",
            world.registry_url()
        ),
    );
    world.write_uncommitted(
        "pkg/src/lib.act",
        "\"\"\"The package root: the wire.\"\"\"\nopen wire;\n\n\"\"\"The parts.\"\"\"\nopen parts;\n",
    );
    world.write_uncommitted("pkg/src/parts/parts.act", "\"\"\"Frames.\"\"\"\nopen frames;\n");
    world.write_uncommitted(
        "pkg/src/parts/frames/frames.act",
        "\"\"\"A frame.\"\"\"\nopen struct Frame {\n    \"\"\"The size.\"\"\"\n    erg size: Int,\n}\n",
    );
    world.write_uncommitted(
        "pkg/src/wire/wire.act",
        &format!("\"\"\"The wire module.\"\"\"\n{wire}"),
    );
    world.commit_package();
    lock(world);
}

/// The verb `read` with one parameter of the type spelled `ty`, after `imports`.
fn reader(imports: &str, ty: &str) -> String {
    format!("{imports}\n{DOC}open verb read(abs value: {ty}) -> Int {{ return 0; }}\n")
}

fn publish_into(world: &World, out: &str, extra: &[&str]) -> Output {
    world.publish_to(&world.registry_url(), "work/wire", out, extra)
}

/// Publishes 1.0.0 with `first` as the source of `wire` and accepts it into
/// the registry.
fn published_first(world: &World, dependencies: &str, first: &str) {
    write_wire(world, "1.0.0", dependencies, first);
    let publish = publish_into(world, "out", &[]);
    assert!(publish.status.success(), "{}", stderr(&publish));
    world.accept("out");
}

/// Writes the lockfile of the package, which the runtime `std` needs, and
/// commits it.
fn lock(world: &World) {
    let lock = actus(world, &world.package_dir(), &["lock"]);
    assert!(lock.status.success(), "{}", stderr(&lock));
    world.commit_package();
}

fn actus(world: &World, directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(directory)
        .env("ACTUS_HOME", world.root.join("home"))
        .output()
        .expect("run the compiler")
}

/// REQ-PKG-0048, REQ-PKG-0055
#[test]
fn respelling_a_type_of_the_standard_library_is_no_change() {
    let world = World::new();
    published_first(&world, "", &reader("import std::io;", "io::IoError"));
    let spellings =
        [("import { open std::io };", "IoError"), ("import std::io as stream;", "stream::IoError")];
    for (index, (imports, ty)) in spellings.into_iter().enumerate() {
        write_wire(&world, "1.0.1", "", &reader(imports, ty));
        let patch = publish_into(&world, &format!("patch{index}"), &[]);
        assert!(patch.status.success(), "`{ty}` is `io::IoError`: {}", stderr(&patch));
    }
}

/// REQ-PKG-0048, REQ-PKG-0055
#[test]
fn respelling_a_type_through_an_open_child_module_is_no_change() {
    let world = World::new();
    published_first(&world, "", &reader("import parts;", "parts::Frame"));
    write_wire(&world, "1.0.1", "", &reader("import parts::frames;", "frames::Frame"));
    let patch = publish_into(&world, "out2", &[]);
    assert!(patch.status.success(), "{}", stderr(&patch));
}

/// REQ-PKG-0048, REQ-PKG-0049, REQ-PKG-0055
#[test]
fn a_type_that_resolves_to_another_declaration_of_the_same_name_is_major() {
    let world = World::new();
    published_first(&world, "", &reader("import parts;", "parts::Frame"));
    let own = "\"\"\"A frame of the wire.\"\"\"\nopen struct Frame {\n    \"\"\"The size.\"\"\"\n    erg size: Int,\n}\n";
    write_wire(&world, "1.0.1", "", &format!("{own}\n{}", reader("", "Frame")));
    let refused = publish_into(&world, "out2", &[]);
    let message = stderr(&refused);
    assert!(!refused.status.success(), "{message}");
    assert!(message.contains("needs a major step"), "{message}");
    assert!(
        message.contains(
            "parameter `value` has type `wire::wire::Frame` instead of `wire::parts::Frame`"
        ),
        "{message}"
    );
}

/// The files of `work/codec`: the root opens `frames`, whose facade opens its
/// child module `header` with the struct `Header`.
const CODEC_FILES: [(&str, &str); 3] = [
    ("src/lib.act", "\"\"\"The package root.\"\"\"\nopen frames;\n"),
    ("src/frames/frames.act", "\"\"\"Frames.\"\"\"\nopen header;\n"),
    (
        "src/frames/header/header.act",
        "\"\"\"A header.\"\"\"\nopen struct Header {\n    erg size: Int,\n}\n",
    ),
];

/// Publishes `work/codec` 1.0.0 into the registry of `world`.
fn publish_codec(world: &World) {
    publish_codec_version(world, "1.0.0");
}

/// Publishes `work/codec` at `version` into the registry of `world`: its
/// archive at the path of the registry's `dl` template and a line added to
/// its index file. Every version has the same files.
fn publish_codec_version(world: &World, version: &str) {
    let source = world.root.join(format!("codec-source-{version}"));
    let manifest =
        format!("[package]\nname = \"codec\"\nversion = \"{version}\"\nkind = \"library\"\n");
    fs::create_dir_all(&source).expect("create the package");
    fs::write(source.join("Actus.toml"), manifest).expect("write the manifest");
    for (relative, text) in CODEC_FILES {
        let path = source.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write a file");
    }
    let scratch = world.root.join(format!("codec-{version}.tar"));
    create_package_archive(&source, &scratch).expect("the archive is built");
    let bytes = fs::read(&scratch).expect("read the archive");
    let checksum = sha256_checksum(&bytes);
    let archive = format!("registry/archives/work/codec/{version}.tar");
    world.write_uncommitted(&archive, "");
    fs::write(world.root.join(&archive), bytes).expect("archive");
    let index = world.root.join("registry/index/work/codec");
    let mut lines = fs::read_to_string(&index).unwrap_or_default();
    lines.push_str(&format!(
        "{{\"name\":\"work/codec\",\"version\":\"{version}\",\"sha256\":\"{checksum}\",\"compiler\":\"0.3.0\",\"runtime\":\"core\",\"dependencies\":[]}}\n"
    ));
    world.write_uncommitted("registry/index/work/codec", &lines);
}

/// The `[dependencies]` line of `work/codec` with the requirement given.
fn codec_dependency(requirement: &str) -> String {
    format!(
        "codec = {{ package = \"work/codec\", version = \"{requirement}\", registry = \"local\" }}\n"
    )
}

const CODEC_DEPENDENCY: &str =
    "codec = { package = \"work/codec\", version = \"^1.0\", registry = \"local\" }\n";

/// REQ-PKG-0048, REQ-PKG-0055, REQ-PKG-0084
#[test]
fn a_dependency_type_reached_through_its_re_export_is_no_change_and_a_moved_one_is_major() {
    let world = World::new();
    publish_codec(&world);
    published_first(
        &world,
        CODEC_DEPENDENCY,
        &reader("import codec::frames::header;", "header::Header"),
    );
    write_wire(
        &world,
        "1.0.1",
        CODEC_DEPENDENCY,
        &reader("import codec::frames;", "frames::Header"),
    );
    let patch = publish_into(&world, "out2", &[]);
    assert!(patch.status.success(), "the same `Header`: {}", stderr(&patch));
    let own = "\"\"\"A header of the wire.\"\"\"\nopen struct Header {\n    \"\"\"The size.\"\"\"\n    erg size: Int,\n}\n";
    write_wire(&world, "1.0.1", CODEC_DEPENDENCY, &format!("{own}\n{}", reader("", "Header")));
    let refused = publish_into(&world, "out3", &[]);
    let message = stderr(&refused);
    assert!(!refused.status.success(), "{message}");
    assert!(
        message.contains("has type `wire::wire::Header` instead of `work/codec@1::Header`"),
        "{message}"
    );
}

/// Publishes 1.0.0 of `wire`, which depends on `work/codec` in its body only,
/// and writes 1.0.1 without the dependency and with the same interface.
fn world_whose_earlier_version_depends_on_codec() -> World {
    let world = World::new();
    publish_codec(&world);
    let body = format!(
        "import codec::frames;\n{DOC}open verb read(abs value: Int) -> Int {{\n    erg header: frames::Header = frames::Header {{ size: 1 }};\n    return header.size;\n}}\n"
    );
    published_first(&world, CODEC_DEPENDENCY, &body);
    write_wire(&world, "1.0.1", "", &reader("", "Int"));
    world
}

/// REQ-PKG-0084, REQ-PKG-0085
#[test]
fn a_dependency_of_the_earlier_version_missing_from_the_registry_refuses_the_publication() {
    let world = world_whose_earlier_version_depends_on_codec();
    fs::remove_file(world.root.join("registry/index/work/codec")).expect("remove codec");
    let refused = publish_into(&world, "out2", &[]);
    let message = stderr(&refused);
    assert!(!refused.status.success(), "no comparison of spellings: {message}");
    assert!(message.contains("the gate `interface`"), "{message}");
    assert!(message.contains("cannot resolve the dependencies of work/wire 1.0.0"), "{message}");
    assert!(message.contains("work/codec"), "{message}");
    assert!(!world.root.join("out2").exists());
}

/// REQ-PKG-0084, REQ-PKG-0085
#[test]
fn offline_a_dependency_of_the_earlier_version_that_is_not_cached_refuses_the_publication() {
    let world = world_whose_earlier_version_depends_on_codec();
    let online = publish_into(&world, "out2", &[]);
    assert!(online.status.success(), "online it is fetched: {}", stderr(&online));
    let cached = cached_entry(&world.root.join("home"), "codec").expect("codec is cached");
    fs::remove_dir_all(&cached).expect("remove the cached codec");
    let refused = publish_into(&world, "out3", &["--offline"]);
    let message = stderr(&refused);
    assert!(!refused.status.success(), "{message}");
    assert!(message.contains("cannot resolve the dependencies of work/wire 1.0.0"), "{message}");
    assert!(message.contains("work/codec 1.0.0 is not in the cache"), "{message}");
    assert!(message.contains("--offline does not allow downloading it"), "{message}");
}

/// The cache entry `<owner>/<name>/<version>` of the package `name` below `root`.
fn cached_entry(root: &Path, name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if path.file_name().is_some_and(|file| file == name) {
            return path.join("1.0.0").is_dir().then(|| path.join("1.0.0"));
        }
        if let Some(found) = cached_entry(&path, name) {
            return Some(found);
        }
    }
    None
}

/// A world with `work/codec` 1.0.0 and `version` published, and `wire` 1.0.0
/// accepted, which requires codec `^1.0` and names its `Header` in `source`.
fn world_with_codec_versions(version: &str, source: &str) -> World {
    let world = World::new();
    publish_codec(&world);
    publish_codec_version(&world, version);
    published_first(&world, &codec_dependency("^1.0"), source);
    world
}

/// REQ-PKG-0086
#[test]
fn a_dependency_type_from_another_series_of_the_dependency_is_major() {
    let source = reader("import codec::frames;", "frames::Header");
    let world = world_with_codec_versions("2.0.0", &source);
    write_wire(&world, "1.0.1", &codec_dependency("^2.0"), &source);
    let refused = publish_into(&world, "out2", &[]);
    let message = stderr(&refused);
    assert!(!refused.status.success(), "codec 2 is another participant type: {message}");
    assert!(message.contains("needs a major step"), "{message}");
    assert!(
        message.contains(
            "parameter `value` has type `work/codec@2::Header` instead of `work/codec@1::Header`"
        ),
        "{message}"
    );
}

/// REQ-PKG-0086
#[test]
fn a_dependency_type_from_a_later_version_of_the_same_series_is_no_change() {
    let source = reader("import codec::frames;", "frames::Header");
    let world = world_with_codec_versions("1.1.0", &source);
    write_wire(&world, "1.0.1", &codec_dependency("^1.1"), &source);
    let patch = publish_into(&world, "out2", &[]);
    assert!(patch.status.success(), "codec 1.1 is in the series 1: {}", stderr(&patch));
}

/// REQ-PKG-0086
#[test]
fn another_series_of_a_dependency_whose_types_are_not_in_the_interface_is_no_change() {
    let body = format!(
        "import codec::frames;\n{DOC}open verb read(abs value: Int) -> Int {{\n    erg header: frames::Header = frames::Header {{ size: 1 }};\n    return header.size;\n}}\n"
    );
    let world = world_with_codec_versions("2.0.0", &body);
    write_wire(&world, "1.0.1", &codec_dependency("^2.0"), &body);
    let patch = publish_into(&world, "out2", &[]);
    assert!(patch.status.success(), "no type of codec is public: {}", stderr(&patch));
}
