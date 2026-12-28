//! Two bodies of one name are two bodies, whichever module or package writes them and whether a
//! program or the compiler makes them: a call reaches the one of its own module. The modules here
//! are one of a program and one of a dependency, and each program runs on every back end.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use std::fs;

const MANIFEST: &str = "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n\
    entry = \"main\"\n\n[dependencies]\ndep = { path = \"deps/dep\" }\n\n[build]\nruntime = \"std\"\n";
const PACKAGE: &str = "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n\
    kind = \"library\"\n\n[build]\nruntime = \"std\"\n";

/// What `main` prints on `backend` beside the module `dep::far`, which is `far`, and the module
/// `near` of the program.
fn printed(label: &str, (far, near, main): (&str, &str, &str), backend: &str) -> String {
    let root = checked_runs::fixture_root(label, backend);
    for (path, text) in [
        ("Actus.toml", MANIFEST),
        ("src/main.act", main),
        ("src/near/near.act", near),
        ("deps/dep/Actus.toml", PACKAGE),
        ("deps/dep/src/lib.act", "open far;\n"),
        ("deps/dep/src/far/far.act", far),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write the source");
    }
    let lock = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    lock.expect("write Actus.lock");
    checked_runs::printed(&root, label, (backend, &[]))
}

/// A module with a contract `name` for a frame of `bytes` bytes, and a verb that gives the count
/// that the encoder of the contract counts.
fn framed(name: &str, bytes: usize) -> String {
    let fields = (0..bytes).map(|byte| format!("erg b{byte}: u8 at {}; ", byte * 8));
    let (fields, sum) = (fields.collect::<String>(), bytes - 4);
    format!(
        "pack FramePack {{ erg storage: Array[u8, {bytes}]; layout little; fields {{ {fields}}} }}\n\
         serialize {name} from FramePack {{ layout little; version u16 at 0; \
         payload bytes at 2 length {}; checksum crc32 over 0 .. {sum} at {sum}; }}\n\
         open verb size() -> Int {{\n\
             erg source = FramePack {{ storage: Array[u8, {bytes}](), }};\n\
             erg output = Buffer[0];\n\
             erg result = frame_encode(value: abs source, output: ins output);\n\
             return case dat result {{ Result.Ok(count) => count as Int, Result.Err(_) => 99, }};\n\
         }}\n",
        sum - 2
    )
}

/// REQ-CG-0089
///
/// The compiler makes a verb `frame_encode` in both modules.
#[test]
fn a_module_calls_the_encoder_of_its_own_contract() {
    let main = "import dep::far;\nimport near;\nverb main() -> Int {\n\
         println(int: far::size());\n println(int: near::size());\n return 0;\n}\n";
    let (far, near) = (framed("Frame", 8), framed("FRAME", 12));
    cli_objects::on_every_backend(|backend| {
        assert_eq!(printed("encoders", (&far, &near, main), backend), "8 12", "{backend}");
    });
}

/// REQ-CG-0089, REQ-CG-0017
///
/// Both modules have a generic verb `pick` that another generic verb of the module calls, and one
/// gives the first participant and one the second.
#[test]
fn a_module_calls_the_instance_of_its_own_generic_verb() {
    let module = |given: &str| {
        format!(
            "open verb pick[T](dat a: T, dat b: T) -> T {{ return {given}; }}\n\
             open verb inner[T](dat a: T, dat b: T) -> T {{ return pick(a: dat a, b: dat b); }}\n"
        )
    };
    let main = "import dep::far;\nimport near;\n\
         verb held(abs n: u8) -> Buffer { erg b = Buffer[0]; append(ins b, n); return b; }\n\
         verb main() -> Int {\n\
             erg first = far::inner(a: held(n: 1u8), b: held(n: 2u8));\n\
             erg second = near::inner(a: held(n: 3u8), b: held(n: 4u8));\n\
             println(int: first[0] as Int);\n println(int: second[0] as Int);\n\
             println(int: far::pick(a: 5, b: 6));\n println(int: near::pick(a: 7, b: 8));\n\
             return 0;\n}\n";
    let (far, near) = (module("a"), module("b"));
    cli_objects::on_every_backend(|backend| {
        assert_eq!(printed("instances", (&far, &near, main), backend), "1 4 5 8", "{backend}");
    });
}
