//! ADR-0139 rule R12 with canonical identities (2026-12-08): the interface a
//! publication records, read from the package's manifest with every type by
//! the declaration it resolves to (ADR-0108).

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::ast::Effect;
use actus::packages::integrity::sha256_checksum;
use actus::packages::interface::{PackageInterface, package_effect_set};
use actus::packages::registry::RegistryContext;
use actus::project::publication::{PublishError, published_version_interface};

/// Packages in the temporary directory, removed at the end.
struct Packages {
    root: PathBuf,
}

impl Packages {
    fn new(files: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-interface-identity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        for (relative, text) in files {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
            fs::write(path, text).expect("write file");
        }
        Self { root }
    }

    /// The interface `actus publish` records for the package in `directory`.
    fn interface(&self, directory: &str) -> Result<PackageInterface, PublishError> {
        let context = RegistryContext::new(None, true);
        published_version_interface(&self.root.join(directory).join("Actus.toml"), &context)
    }
}

impl Drop for Packages {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The manifest of the library `name`, with the runtime `std`.
fn manifest(name: &str, dependencies: &str) -> String {
    format!(
        "[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nkind = \"library\"\n\n[build]\nruntime = \"std\"\n\n[dependencies]\n{dependencies}"
    )
}

const WIRE: &str = "import std::io;\n\
     open struct Log { erg count: Int, }\n\
     open enum Outcome { Done(Log), Failed(io::IoError) }\n\
     open role Show {\n    verb show(abs self: Log) -> Int;\n}\n\
     open perform Show for Log {\n    verb show(abs self: Log) -> Int { return 0; }\n}\n\
     open verb record(ins log: Log, abs error: io::IoError) -> Result[Int, Log] { return Result.Ok(0); }\n\
     open verb keep[T](dat value: T) -> T { return value; }\n";

fn greeting(wire: &str) -> Packages {
    Packages::new(&[
        ("greeting/Actus.toml", &manifest("greeting", "")),
        ("greeting/src/lib.act", "open wire;\n"),
        ("greeting/src/wire/wire.act", wire),
    ])
}

/// REQ-PKG-0048
#[test]
fn the_text_names_every_type_by_its_canonical_identity_and_has_a_stable_hash() {
    let interface = greeting(WIRE).interface("greeting").unwrap_or_else(|error| panic!("{error}"));
    let expected = "actus-interface 2\n\
        enum wire::Outcome { Done(greeting::wire::Log), Failed(std::io::IoError) }\n\
        perform greeting::wire::Show for greeting::wire::Log { verb show(abs self: greeting::wire::Log) -> builtin::Int }\n\
        role wire::Show { verb show(abs self: greeting::wire::Log) -> builtin::Int }\n\
        struct wire::Log { erg count: builtin::Int }\n\
        verb wire::keep[T](dat value: T) -> T\n\
        verb wire::record(ins log: greeting::wire::Log, abs error: std::io::IoError) -> builtin::Result[builtin::Int, greeting::wire::Log]\n";
    assert_eq!(interface.text(), expected);
    assert_eq!(interface.hash(), sha256_checksum(expected.as_bytes()));
    assert_eq!(
        interface.hash(),
        "sha256:1b9a0303ce49aa7cc82d3c7db5d2b039919d27d037bf863210f03b7e56b6491c"
    );
}

/// REQ-PKG-0048
#[test]
fn two_spellings_of_one_declaration_give_one_text() {
    let written = |imports: &str, ty: &str| {
        let wire = format!("{imports}\nopen verb fail(abs error: {ty}) -> Int {{ return 0; }}\n");
        greeting(&wire).interface("greeting").unwrap_or_else(|error| panic!("{error}")).text()
    };
    let qualified = written("import std::io;", "io::IoError");
    assert!(qualified.contains("abs error: std::io::IoError"), "{qualified}");
    assert_eq!(qualified, written("import { open std::io };", "IoError"));
    assert_eq!(qualified, written("import std::io as stream;", "stream::IoError"));
}

/// A dependency `codec` whose root opens the modules `frames` and `other`,
/// each with a struct `Header`, and a package `app` that names one of them.
fn two_headers(wire: &str) -> Packages {
    Packages::new(&[
        ("codec/Actus.toml", &manifest("codec", "")),
        ("codec/src/lib.act", "open frames;\nopen other;\n"),
        ("codec/src/frames/frames.act", "open struct Header { erg size: Int, }\n"),
        ("codec/src/other/other.act", "open struct Header { erg bytes: Int, }\n"),
        ("app/Actus.toml", &manifest("app", "codec = { path = \"../codec\" }\n")),
        ("app/src/lib.act", "open wire;\n"),
        ("app/src/wire/wire.act", wire),
    ])
}

/// The identity of a type is the package, the module the package's facade
/// exports it from and its name, so two exported types of one name in two
/// modules of one dependency would have one identity. The module layer never
/// lets such a dependency be used: its two types collide in the facade that
/// exports them, whichever of them the importer names, so the interface is
/// not read and the publication is refused.
///
/// REQ-PKG-0048, REQ-PKG-0085
#[test]
fn two_types_of_one_name_in_two_modules_of_a_dependency_are_never_one_identity() {
    for (import, ty) in [("codec::frames", "frames::Header"), ("codec::other", "other::Header")] {
        let wire =
            format!("import {import};\nopen verb read(abs value: {ty}) -> Int {{ return 0; }}\n");
        let error = two_headers(&wire).interface("app").expect_err("the two types collide");
        let message = error.to_string();
        assert_eq!(error.gate(), "interface");
        assert!(message.contains("struct `Header` would collide between modules"), "{message}");
    }
}

/// The receiver of a role declaration, written `self: Self` (ADR-0014), is
/// any type that performs the role and names no declaration, so the interface
/// writes it as `Self` and a publication of the package is not refused.
///
/// REQ-PKG-0048
#[test]
fn the_receiver_of_a_role_declaration_is_written_self() {
    let wire = WIRE.replace(
        "open role Show {\n    verb show(abs self: Log) -> Int;",
        "open role Show {\n    verb show(abs self: Self) -> Int;",
    );
    assert_ne!(wire, WIRE, "the fixture names the receiver");
    let interface = greeting(&wire).interface("greeting").unwrap_or_else(|error| panic!("{error}"));
    assert!(
        interface
            .text()
            .contains("role wire::Show { verb show(abs self: Self) -> builtin::Int }\n"),
        "{}",
        interface.text()
    );
}

/// A builtin type has its builtin identity where an open verb writes it, so
/// the interface names it and a publication of the package is not refused.
/// `f64` and the other names below were unknown where a program wrote them
/// and the interface was refused: "the type `f64` resolves to no declaration".
///
/// REQ-CG-0049, REQ-PKG-0048
#[test]
fn a_builtin_type_that_an_open_verb_writes_is_named_by_its_builtin_identity() {
    let wire = "open verb half(erg value: f64, erg ratio: f32, erg bits: u7) -> f64 { return value; }\n\
        open verb fail(abs error: SerializationError) -> Int { return 0; }\n";
    let interface = greeting(wire).interface("greeting").unwrap_or_else(|error| panic!("{error}"));
    let expected = "actus-interface 2\n\
        verb wire::fail(abs error: builtin::SerializationError) -> builtin::Int\n\
        verb wire::half(erg value: builtin::f64, erg ratio: builtin::f32, erg bits: builtin::u7) -> builtin::f64\n";
    assert_eq!(interface.text(), expected);
}

/// A name that is no builtin type and that no declaration has still has no
/// identity, so the interface is not read.
///
/// REQ-CG-0049, REQ-PKG-0048
#[test]
fn a_type_that_no_declaration_has_is_not_named_by_an_interface() {
    let wire = "open role Scale {\n    verb scale(abs self: Self, erg by: Float) -> Int;\n}\n";
    let error = greeting(wire).interface("greeting").expect_err("`Float` names nothing");
    let message = error.to_string();
    assert_eq!(error.gate(), "interface");
    assert!(message.contains("the type `Float` resolves to no declaration"), "{message}");
}

/// REQ-EFF-0001, REQ-EFF-0003
#[test]
fn the_effect_set_read_without_a_plan_is_the_effect_set_of_the_interface() {
    let wire = "meta effect(\"filesystem\", \"blocking\")\nopen verb save() -> Int { return 0; }\n\
        open role Net {\n    meta effect(\"network\")\n    verb send(abs self: Int) -> Int;\n}\n";
    let packages = greeting(wire);
    let read = package_effect_set(&packages.root.join("greeting/src"))
        .unwrap_or_else(|error| panic!("{error}"));
    let interface = packages.interface("greeting").unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(read, interface.effect_set());
    assert_eq!(read, [Effect::Blocking, Effect::Filesystem, Effect::Network]);
}

/// A path dependency `codec` at `version` with one struct `Header`, and a
/// package `app` whose verb takes it.
fn header_at(version: &str) -> Packages {
    let codec = manifest("codec", "").replace("1.0.0", version);
    Packages::new(&[
        ("codec/Actus.toml", &codec),
        ("codec/src/lib.act", "open frames;\n"),
        ("codec/src/frames/frames.act", "open struct Header { erg size: Int, }\n"),
        ("app/Actus.toml", &manifest("app", "codec = { path = \"../codec\" }\n")),
        ("app/src/lib.act", "open wire;\n"),
        (
            "app/src/wire/wire.act",
            "import codec::frames;\nopen verb read(abs value: frames::Header) -> Int { return 0; }\n",
        ),
    ])
}

/// A type of a dependency is written with the compatibility series of the
/// dependency's version: the major from 1.0.0 on, `major.minor` for 0.x and
/// the whole version for 0.0.x, as a caret requirement reads them.
///
/// REQ-PKG-0086
#[test]
fn a_dependency_type_is_written_with_the_series_of_its_version() {
    for (version, series) in [("1.4.2", "1"), ("2.0.0", "2"), ("0.4.1", "0.4"), ("0.0.3", "0.0.3")]
    {
        let text =
            header_at(version).interface("app").unwrap_or_else(|error| panic!("{error}")).text();
        let expected =
            format!("verb wire::read(abs value: codec@{series}::Header) -> builtin::Int");
        assert!(text.contains(&expected), "{version}: {text}");
    }
}

/// REQ-PKG-0086, REQ-PKG-0004
#[test]
fn the_series_of_a_version_is_what_a_caret_requirement_on_it_keeps() {
    let series = |text: &str| {
        actus::configuration::Version::parse(text)
            .and_then(|version| version.compatibility_series())
            .expect("a version")
    };
    assert_eq!(series("1.4.2"), "1");
    assert_eq!(series("12.0.0-rc.1"), "12");
    assert_eq!(series("0.4.1"), "0.4");
    assert_eq!(series("0.0.3"), "0.0.3");
}
