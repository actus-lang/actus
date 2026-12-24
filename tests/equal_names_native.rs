//! The names of a program do not decide what it does: a program, two modules
//! and a package that all declare a `Cell`, a `Tell`, a `show` and more, public
//! and private, that open, select and alias one another and give one another's
//! generic verbs their types, print what the same program with unique names
//! prints. The programs are generated; `ACTUS_EQUAL_NAMES=1000..1200` runs others.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;
#[path = "equal_names_native/programs.rs"]
mod programs;

use std::fs;

use programs::{Names, World};

const MANIFEST: &str = "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n\
    entry = \"main\"\n\n[dependencies]\ndep = { path = \"deps/dep\" }\n\n[build]\nruntime = \"std\"\n";
const PACKAGE: &str = "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n\
    kind = \"library\"\n\n[build]\nruntime = \"std\"\n";

/// What the program of `seed` with `names` prints on `backend`.
fn printed(seed: u64, names: Names, backend: &str) -> String {
    let label = format!("{}-{seed}", if names == Names::Shared { "shared" } else { "unique" });
    let root = checked_runs::fixture_root(&label, backend);
    let files = World::new(seed).files(seed, names);
    let fixed = [
        ("Actus.toml", MANIFEST),
        ("deps/dep/Actus.toml", PACKAGE),
        ("deps/dep/src/lib.act", "open dep;\n"),
    ];
    let fixed = fixed.map(|(path, text)| (path.to_owned(), text.to_owned()));
    for (path, text) in files.into_iter().chain(fixed) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write the source");
    }
    let lock = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    lock.expect("write Actus.lock");
    checked_runs::printed(&root, &label, (backend, &[]))
}

fn seeds() -> std::ops::Range<u64> {
    let Ok(written) = std::env::var("ACTUS_EQUAL_NAMES") else { return 0..12 };
    let (first, last) = written.split_once("..").expect("a range of seeds");
    first.parse().expect("the first seed")..last.parse().expect("the last seed")
}

/// REQ-MOD-0008, REQ-MOD-0010, REQ-MOD-0011, REQ-MOD-0013, REQ-MOD-0021
/// REQ-MOD-0026, REQ-MOD-0027, REQ-MOD-0028
#[test]
fn a_program_with_shared_names_does_what_the_one_with_unique_names_does() {
    for seed in seeds() {
        cli_objects::on_every_backend(|backend| {
            let expected = printed(seed, Names::Unique, backend);
            let shared = printed(seed, Names::Shared, backend);
            assert_eq!(shared, expected, "seed {seed} on {backend}");
        });
    }
}

/// GitHub issue #352: a role names what a participant can do and is no type, so it may have the
/// name of the struct, the enum or the pack that performs it.
///
/// REQ-TYPE-0080
#[test]
fn a_role_may_have_the_name_of_the_type_that_performs_it() {
    let pack = "pack Mark { erg storage: u8; layout little; fields { erg on: u8 at 0; } }";
    for (label, declaration, own, made) in [
        ("struct", "struct Mark { n: Int, }", "self.n", "Mark { n: 4, }"),
        (
            "enum",
            "enum Mark { On, Off, }",
            "case abs self { Mark.On => 4, Mark.Off => 5, }",
            "Mark.On",
        ),
        ("pack", pack, "self.on as Int", "Mark { storage: 4, }"),
    ] {
        let source = format!(
            "{declaration}
role Mark {{ verb mark(abs self: Self) -> Int; }}
perform Mark for Mark {{ verb mark(abs self: Mark) -> Int {{ return {own}; }} }}
verb main() -> Int {{ erg m = {made}; println(int: mark(self: abs m)); return 0; }}
"
        );
        checked_runs::assert_prints(&format!("role-and-{label}"), &source, "4");
    }
}
