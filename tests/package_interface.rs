//! ADR-0139 rules R12, R13 and R14: the interface of a package, its hash,
//! the comparison of two interfaces and the effect set.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::ast::Effect;
use actus::configuration::Version;
use actus::packages::integrity::sha256_checksum;
use actus::packages::interface::{
    ChangeKind, InterfaceChange, PackageInterface, VersionStep, change_step, compare_interfaces,
    release_step, required_step,
};
use actus::packages::registry::RegistryContext;
use actus::project::publication::published_version_interface;

/// An edit of the text of a source file.
type Edit = fn(&str) -> String;

/// A package source directory in the temporary directory, removed at the end.
struct Package {
    root: PathBuf,
}

impl Package {
    fn new(files: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-interface-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create the package");
        fs::write(
            root.join("Actus.toml"),
            "[package]\nname = \"figures\"\nversion = \"1.0.0\"\nkind = \"library\"\n",
        )
        .expect("write the manifest");
        for (relative, text) in files {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
            fs::write(path, text).expect("write file");
        }
        Self { root }
    }

    fn interface(&self) -> PackageInterface {
        published_version_interface(
            &self.root.join("Actus.toml"),
            &RegistryContext::new(None, true),
        )
        .unwrap_or_else(|error| panic!("{error}"))
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const SHAPES: &str = r#"
open const LIMIT: Int = 8;

open struct Point {
    erg x: Int,
    erg y: Int,
}

open enum Shape {
    Dot,
    Line(Int),
    Box { width: Int, height: Int },
}

open role Sink {
    meta effect("filesystem")
    verb put(ins self: Point, dat value: Int) -> Int;
    verb size(abs self: Point) -> Int;
}

open perform Sink for Point {
    meta effect("filesystem")
    verb put(ins self: Point, dat value: Int) -> Int { return value; }
    verb size(abs self: Point) -> Int { return 0; }
}

meta effect("filesystem", "blocking")
open verb archive(dat log: Buffer, abs name: String) -> Int { return 0; }

open verb area(abs shape: Shape) -> Int { return 1; }

verb private_helper() -> Int { return 0; }
"#;

fn shapes(edit: impl Fn(&str) -> String) -> Package {
    Package::new(&[("src/shapes/shapes.act", &edit(SHAPES))])
}

fn version(text: &str) -> Version {
    Version::parse(text).expect("a version")
}

/// The changes from the shapes package to the one `edit` makes.
fn changes_of(edit: impl Fn(&str) -> String) -> Vec<InterfaceChange> {
    compare_interfaces(&shapes(|text| text.to_owned()).interface(), &shapes(edit).interface())
}

fn kinds(changes: &[InterfaceChange]) -> Vec<ChangeKind> {
    changes.iter().map(|change| change.kind).collect()
}

/// REQ-PKG-0047, REQ-PKG-0048
#[test]
fn the_interface_text_has_one_line_for_every_kind_of_public_declaration() {
    let text = shapes(|text| text.to_owned()).interface().text();
    let expected = "actus-interface 2\n\
        const shapes::LIMIT: builtin::Int\n\
        enum shapes::Shape { Dot, Line(builtin::Int), Box { width: builtin::Int, height: builtin::Int } }\n\
        perform figures::shapes::Sink for figures::shapes::Point { verb put(ins self: figures::shapes::Point, dat value: builtin::Int) -> builtin::Int effects(filesystem); verb size(abs self: figures::shapes::Point) -> builtin::Int }\n\
        role shapes::Sink { verb put(ins self: figures::shapes::Point, dat value: builtin::Int) -> builtin::Int effects(filesystem); verb size(abs self: figures::shapes::Point) -> builtin::Int }\n\
        struct shapes::Point { erg x: builtin::Int, erg y: builtin::Int }\n\
        verb shapes::archive(dat log: builtin::Buffer, abs name: builtin::String) -> builtin::Int effects(blocking, filesystem)\n\
        verb shapes::area(abs shape: figures::shapes::Shape) -> builtin::Int\n";
    assert_eq!(text, expected, "a private verb is not part of the interface");
}

/// REQ-CG-0089
#[test]
fn a_drop_contract_is_a_method_of_a_role_of_the_language() {
    let package = Package::new(&[(
        "src/logs/logs.act",
        "open struct Log { id: Int, }\n\
         open perform Drop for Log { verb drop(ins self: Log) { println(int: self.id); } }\n",
    )]);
    let text = package.interface().text();
    assert!(
        text.contains(
            "perform Drop for figures::logs::Log { verb drop(ins self: figures::logs::Log) }"
        ),
        "{text}"
    );
}

/// An intrinsic is an action a package offers, like any verb.
///
/// REQ-PKG-0047, REQ-TYPE-0043
#[test]
fn an_intrinsic_verb_is_a_verb_of_the_interface() {
    let source = "meta effect(\"allocation\")\nmeta intrinsic(\"box\")\n\
        open verb made[T](dat value: T) -> Option[T];\n";
    let text = Package::new(&[("src/blocks/blocks.act", source)]).interface().text();
    let line = "verb blocks::made[T](dat value: T) -> builtin::Option[T] effects(allocation)\n";
    assert!(text.contains(&format!("\n{line}")), "{text}");
}

/// REQ-PKG-0048
#[test]
fn the_hash_is_the_sha256_of_the_text_and_is_stable() {
    let interface = shapes(|text| text.to_owned()).interface();
    assert_eq!(interface.hash(), sha256_checksum(interface.text().as_bytes()));
    assert_eq!(
        interface.hash(),
        "sha256:dade0f4bd849eb40249e0035d94390f6d94fdac90a52a9a373a5d8af6575eb35"
    );
    assert_eq!(interface.hash(), shapes(|text| text.to_owned()).interface().hash());
}

/// REQ-PKG-0048
#[test]
fn the_order_of_the_sources_and_the_bodies_and_documents_do_not_change_the_hash() {
    let base = shapes(|text| text.to_owned()).interface().hash();
    let reversed = {
        let mut blocks = SHAPES.trim().split("\n\n").collect::<Vec<_>>();
        blocks.reverse();
        let blocks = blocks.join("\n\n");
        Package::new(&[("src/shapes/shapes.act", &blocks)]).interface().hash()
    };
    assert_eq!(base, reversed, "the order of the declarations");
    let split = Package::new(&[
        ("src/shapes/shapes.act", "open data;\nopen verbs;\n"),
        (
            "src/shapes/data.act",
            "open const LIMIT: Int = 8;\nopen struct Point {\n    erg x: Int,\n    erg y: Int,\n}\nopen enum Shape {\n    Dot,\n    Line(Int),\n    Box { width: Int, height: Int },\n}\nopen role Sink {\n    meta effect(\"filesystem\")\n    verb put(ins self: Point, dat value: Int) -> Int;\n    verb size(abs self: Point) -> Int;\n}\nopen perform Sink for Point {\n    meta effect(\"filesystem\")\n    verb put(ins self: Point, dat value: Int) -> Int { return value; }\n    verb size(abs self: Point) -> Int { return 0; }\n}\n",
        ),
        (
            "src/shapes/verbs.act",
            "meta effect(\"blocking\", \"filesystem\")\nopen verb archive(dat log: Buffer, abs name: String) -> Int { return 0; }\nopen verb area(abs shape: Shape) -> Int { return 1; }\nverb private_helper() -> Int { return 0; }\n",
        ),
    ]);
    assert_eq!(base, split.interface().hash(), "the files the declarations are in");
    let edited = shapes(|text| {
        text.replace("{ return 1; }", "{ return 2 + 3; }")
            .replace("open const LIMIT: Int = 8;", "open const LIMIT: Int = 9;")
            .replace(
                "verb private_helper() -> Int { return 0; }",
                "verb private_helper(abs x: Int) -> Int { return x; }",
            )
    });
    assert_eq!(base, edited.interface().hash(), "bodies, values and private declarations");
}

/// REQ-PKG-0047
#[test]
fn modules_that_are_files_and_directories_are_both_part_of_the_interface() {
    let package = Package::new(&[
        ("src/wire/wire.act", "open verb frame(abs value: Int) -> Int { return value; }\n"),
        ("src/codec.act", "open verb encode(abs value: Int) -> Int { return value; }\n"),
        ("src/main.act", "open verb main() -> Int { return 0; }\n"),
    ]);
    let text = package.interface().text();
    assert!(text.contains("verb codec::encode(abs value: builtin::Int) -> builtin::Int"), "{text}");
    assert!(text.contains("verb wire::frame(abs value: builtin::Int) -> builtin::Int"), "{text}");
    assert!(!text.contains("main"), "the entry file is not a module: {text}");
}

/// REQ-PKG-0047
#[test]
fn a_module_that_cannot_be_read_names_itself() {
    let package = Package::new(&[("src/broken/broken.act", "open verb nothing( {\n")]);
    let error = published_version_interface(
        &package.root.join("Actus.toml"),
        &RegistryContext::new(None, true),
    )
    .expect_err("a syntax error");
    assert_eq!(error.gate(), "interface");
    assert!(error.to_string().contains(": module `broken`: "), "{error}");
}

/// REQ-PKG-0049
#[test]
fn every_change_of_a_role_is_a_major_change() {
    let roles = ["erg", "abs", "ins", "dat"];
    let touch = |role: &str| {
        Package::new(&[(
            "src/touch/touch.act",
            &format!("open verb touch({role} item: Point) -> Int {{ return 0; }}\nopen struct Point {{ erg x: Int, }}\n"),
        )])
        .interface()
    };
    for from in roles {
        for to in roles.into_iter().filter(|to| *to != from) {
            let changes = compare_interfaces(&touch(from), &touch(to));
            assert_eq!(kinds(&changes), [ChangeKind::ParameterRoleChanged], "{from} -> {to}");
            assert_eq!(change_step(&changes), VersionStep::Major, "{from} -> {to}");
            assert!(changes[0].detail.contains(from) && changes[0].detail.contains(to));
        }
    }
}

/// REQ-PKG-0049
#[test]
fn parameter_and_return_changes_are_major() {
    let cases: [(&str, Edit, ChangeKind); 6] = [
        (
            "added",
            |t| t.replace("area(abs shape: Shape)", "area(abs shape: Shape, abs scale: Int)"),
            ChangeKind::ParameterAdded,
        ),
        (
            "removed",
            |t| t.replace("archive(dat log: Buffer, abs name: String)", "archive(dat log: Buffer)"),
            ChangeKind::ParameterRemoved,
        ),
        (
            "renamed",
            |t| t.replace("area(abs shape: Shape)", "area(abs figure: Shape)"),
            ChangeKind::ParameterRenamed,
        ),
        (
            "retyped",
            |t| t.replace("area(abs shape: Shape)", "area(abs shape: Point)"),
            ChangeKind::ParameterRetyped,
        ),
        (
            "return type",
            |t| t.replace("area(abs shape: Shape) -> Int", "area(abs shape: Shape) -> Bool"),
            ChangeKind::ReturnChanged,
        ),
        (
            "return access",
            |t| t.replace("area(abs shape: Shape) -> Int", "area(abs shape: Shape) -> abs Int"),
            ChangeKind::ReturnChanged,
        ),
    ];
    for (label, edit, kind) in cases {
        let changes = changes_of(edit);
        assert_eq!(kinds(&changes), [kind], "{label}: {changes:?}");
        assert_eq!(change_step(&changes), VersionStep::Major, "{label}");
    }
}

/// REQ-PKG-0049
#[test]
fn removed_renamed_and_shaped_declarations_are_major() {
    let removed =
        changes_of(|t| t.replace("open verb area(abs shape: Shape) -> Int { return 1; }", ""));
    assert_eq!(kinds(&removed), [ChangeKind::DeclarationRemoved]);
    assert_eq!(change_step(&removed), VersionStep::Major);
    let renamed = changes_of(|t| t.replace("open verb area(", "open verb surface("));
    assert_eq!(kinds(&renamed), [ChangeKind::DeclarationRemoved, ChangeKind::DeclarationAdded]);
    assert_eq!(change_step(&renamed), VersionStep::Major, "a rename removes a name");
    let cases: [(&str, Edit); 6] = [
        ("field removed", |t| t.replace("    erg y: Int,\n", "")),
        ("field renamed", |t| t.replace("erg y: Int", "erg z: Int")),
        ("field retyped", |t| t.replace("erg y: Int", "erg y: Bool")),
        ("field added", |t| t.replace("    erg y: Int,\n", "    erg y: Int,\n    erg z: Int,\n")),
        ("variant removed", |t| t.replace("    Line(Int),\n", "")),
        ("variant retyped", |t| t.replace("Line(Int)", "Line(Bool)")),
    ];
    for (label, edit) in cases {
        let changes = changes_of(edit);
        assert_eq!(kinds(&changes), [ChangeKind::FieldOrVariantChanged], "{label}");
        assert_eq!(change_step(&changes), VersionStep::Major, "{label}");
    }
    let constant = changes_of(|t| t.replace("LIMIT: Int", "LIMIT: u8"));
    assert_eq!(kinds(&constant), [ChangeKind::ConstantRetyped]);
}

/// REQ-PKG-0049
#[test]
fn role_methods_are_part_of_the_signature() {
    let removed = changes_of(|t| t.replacen("    verb size(abs self: Point) -> Int;\n", "", 1));
    assert_eq!(kinds(&removed), [ChangeKind::MethodChanged]);
    assert_eq!(change_step(&removed), VersionStep::Major);
    let changed = changes_of(|t| {
        t.replacen(
            "verb put(ins self: Point, dat value: Int) -> Int;",
            "verb put(ins self: Point, abs value: Int) -> Int;",
            1,
        )
    });
    assert_eq!(kinds(&changed), [ChangeKind::ParameterRoleChanged]);
    assert!(changed[0].detail.starts_with("method `put`"), "{}", changed[0].detail);
}

/// REQ-PKG-0049, REQ-EFF-0001
#[test]
fn an_effect_added_is_major_and_an_effect_removed_is_minor() {
    let added = changes_of(|t| {
        t.replace(
            "meta effect(\"filesystem\", \"blocking\")",
            "meta effect(\"filesystem\", \"blocking\", \"network\")",
        )
    });
    assert_eq!(kinds(&added), [ChangeKind::EffectAdded]);
    assert_eq!(change_step(&added), VersionStep::Major);
    let removed = changes_of(|t| {
        t.replace("meta effect(\"filesystem\", \"blocking\")", "meta effect(\"filesystem\")")
    });
    assert_eq!(kinds(&removed), [ChangeKind::EffectRemoved]);
    assert_eq!(change_step(&removed), VersionStep::Minor);
}

/// REQ-PKG-0049
#[test]
fn a_new_declaration_is_minor_and_no_change_is_patch() {
    let added = changes_of(|t| {
        format!("{t}\nopen verb perimeter(abs shape: Shape) -> Int {{ return 4; }}\n")
    });
    assert_eq!(kinds(&added), [ChangeKind::DeclarationAdded]);
    assert_eq!(change_step(&added), VersionStep::Minor);
    let same = changes_of(|t| t.replace("{ return 1; }", "{ return 7; }"));
    assert!(same.is_empty());
    assert_eq!(change_step(&same), VersionStep::Patch);
    let mixed = changes_of(|t| {
        format!("{t}\nopen verb perimeter(abs shape: Shape) -> Int {{ return 4; }}\n")
            .replace("area(abs shape: Shape) -> Int", "area(abs shape: Shape) -> Bool")
    });
    assert_eq!(change_step(&mixed), VersionStep::Major, "the highest step wins");
}

/// REQ-PKG-0050
#[test]
fn before_1_0_the_steps_shift_one_place() {
    let before = version("0.3.0");
    assert_eq!(required_step(VersionStep::Major, &before), VersionStep::Minor);
    assert_eq!(required_step(VersionStep::Minor, &before), VersionStep::Patch);
    assert_eq!(required_step(VersionStep::Patch, &before), VersionStep::Patch);
    let after = version("1.0.0");
    assert_eq!(required_step(VersionStep::Major, &after), VersionStep::Major);
    assert_eq!(required_step(VersionStep::Minor, &after), VersionStep::Minor);
    assert_eq!(required_step(VersionStep::Patch, &after), VersionStep::Patch);
    assert_eq!(release_step(&version("1.2.3"), &version("1.2.4")), Some(VersionStep::Patch));
    assert_eq!(release_step(&version("1.2.3"), &version("1.3.0")), Some(VersionStep::Minor));
    assert_eq!(release_step(&version("1.2.3"), &version("2.0.0")), Some(VersionStep::Major));
    assert_eq!(release_step(&version("0.3.0"), &version("0.4.0")), Some(VersionStep::Minor));
    assert_eq!(release_step(&version("1.2.3"), &version("1.2.3")), None);
    assert_eq!(release_step(&version("1.2.3"), &version("1.2.2")), None);
    assert!(
        release_step(&version("0.3.0"), &version("0.4.0"))
            >= Some(required_step(VersionStep::Major, &before))
    );
    assert!(
        release_step(&version("0.3.0"), &version("0.3.1"))
            < Some(required_step(VersionStep::Major, &before))
    );
}

/// REQ-EFF-0001
#[test]
fn the_effect_set_is_the_union_of_the_effects_of_the_public_verbs_and_role_methods() {
    let interface = shapes(|text| text.to_owned()).interface();
    assert_eq!(interface.effect_set(), [Effect::Blocking, Effect::Filesystem]);
    let none = Package::new(&[("src/pure/pure.act", "open verb one() -> Int { return 1; }\n")]);
    assert!(none.interface().effect_set().is_empty());
    let private_only = Package::new(&[(
        "src/hidden/hidden.act",
        "meta effect(\"network\")\nverb helper() -> Int { return 1; }\nopen verb one() -> Int { return 1; }\n",
    )]);
    assert!(
        private_only.interface().effect_set().is_empty(),
        "a private verb's effects are not public"
    );
    let in_role = Package::new(&[(
        "src/roles/roles.act",
        "open struct Handle { erg id: Int, }\nopen role Net {\n    meta effect(\"network\")\n    verb send(ins self: Handle) -> Int;\n}\n",
    )]);
    assert_eq!(in_role.interface().effect_set(), [Effect::Network]);
}

/// REQ-PKG-0064
#[test]
fn the_root_file_of_a_library_is_not_a_module_of_the_interface() {
    let without = shapes(|text| text.to_owned()).interface();
    let library = Package::new(&[
        (
            "src/lib.act",
            "\"\"\"Root.\"\"\"\n\n\"\"\"Re-export the shapes module.\"\"\"\nopen shapes;\n",
        ),
        ("src/shapes/shapes.act", SHAPES),
    ]);
    assert_eq!(library.interface().text(), without.text());
    assert_eq!(library.interface().hash(), without.hash());
}
