//! A type whose values take more bytes than a value can have is rejected by
//! `actus check`, not by the build (ADR-0046).

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

type Files<'a> = [(&'a str, &'a str)];

/// Whether `actus` with `arguments` accepts a project of `files`, and what it
/// writes, with the paths of Windows written like the others.
fn run(arguments: &[&str], files: &Files<'_>) -> (bool, String) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let root: PathBuf =
        std::env::temp_dir().join(format!("actus-oversized-{}-{next}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let manifest =
        "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
    let lock = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";
    for (path, text) in [("Actus.toml", manifest), ("Actus.lock", lock)].iter().chain(files) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    }
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(&root)
        .output()
        .expect("run actus");
    let _ = fs::remove_dir_all(&root);
    (output.status.success(), String::from_utf8_lossy(&output.stderr).replace('\\', "/"))
}

fn check(main: &str) -> (bool, String) {
    run(&["check"], &[("src/main.act", main)])
}

/// REQ-TYPE-0038
#[test]
fn a_type_whose_values_are_too_large_is_rejected_where_it_is_written() {
    for (main, place, type_name, bytes) in [
        (
            "struct Pair { a: Array[u8, 3000000000], b: Array[u8, 3000000000], }\nverb main() {}\n",
            "1:1",
            "Pair",
            "6000000000",
        ),
        (
            "struct Half { a: Array[u8, 1500000000], }\nenum Both { Two(Half, Half), None, }\nverb main() {}\n",
            "2:1",
            "Both",
            "3000000004",
        ),
        (
            "const MANY: Usize = 1073741824;\nstruct Words { a: Array[u16, MANY], }\nverb main() {}\n",
            "2:1",
            "Words",
            "2147483648",
        ),
        (
            "verb main() {\n    erg words = Array[Int, 600000000]();\n}\n",
            "2:17",
            "Array[Int,600000000]",
            "2400000000",
        ),
        (
            "verb seen(abs words: Array[Int, 600000000]) {}\nverb main() {}\n",
            "1:22",
            "Array[Int,600000000]",
            "2400000000",
        ),
        (
            "meta repr(C, align(4096u32))\nstruct Page { n: Int, }\nverb main() {\n    erg pages = Array[Page, 600000]();\n}\n",
            "4:17",
            "Array[Page,600000]",
            "2457600000",
        ),
        (
            "verb main() {\n    erg arena = Arena[2147483640]();\n}\n",
            "2:17",
            "Arena[2147483640]",
            "2147483648",
        ),
        (
            "struct Cell[T] { value: T, n: Int, }\nverb main() {\n    erg cell = Cell[Array[u8, 2147483647]] { value: Array[u8, 2147483647](), n: 1, };\n}\n",
            "3:16",
            "Cell[Array[u8,2147483647]]",
            "2147483652",
        ),
        (
            "enum Msg { Wide(u64), Three(Int, Int, Int), }\nstruct Many { a: Array[Msg, 100000000], }\nverb main() {}\n",
            "2:1",
            "Many",
            "2400000000",
        ),
    ] {
        let (accepted, errors) = check(main);
        assert!(!accepted, "{main}");
        let expected = [
            format!("src/main.act: error[E1170] at {place}:"),
            format!("a value of the type `{type_name}` takes {bytes} bytes"),
        ];
        assert!(expected.iter().all(|part| errors.contains(part)), "{expected:?}: {errors}");
    }
}

/// A generic verb makes the type of its type parameter, in the same module or
/// in another one, and the call that gives the parameter is the place.
///
/// REQ-TYPE-0038
#[test]
fn a_call_that_makes_a_generic_verb_hold_too_much_is_rejected() {
    let library = "struct Cell[T] { value: T, n: Int, }\n\
        verb rows[T](dat row: T) {\n    erg all = Array[T, 1000000]();\n}\n\
        open verb fill[T](dat row: T) {\n    rows(row: dat Cell[T] { value: row, n: 1, });\n}\n";
    let main = "verb main() {\n    fill(row: dat Array[u8, 100]());\n    fill(row: dat Array[u8, 3000]());\n}\n";
    let alone = format!("{}{main}", library.replace("open verb", "verb"));
    let (accepted, errors) = check(&alone);
    assert!(!accepted && errors.contains("error[E1170] at 10:5"), "{errors}");
    assert!(errors.contains("that `fill` makes takes 3004000000 bytes"), "{errors}");

    let middle =
        "import { lib, };\nopen verb pass[T](dat row: T) {\n    lib::fill(row: dat row);\n}\n";
    let imported =
        "import { middle, };\nverb main() {\n    middle::pass(row: dat Array[u8, 3000]());\n}\n";
    let files = [
        ("src/main.act", imported),
        ("src/middle/middle.act", "open verbs;\n"),
        ("src/middle/verbs.act", middle),
        ("src/lib/lib.act", "open rows;\n"),
        ("src/lib/rows.act", library),
    ];
    let (accepted, errors) = run(&["check"], &files);
    assert!(!accepted && errors.contains("src/main.act: error[E1170] at 3:5"), "{errors}");
    assert!(errors.contains("that `middle::pass` makes takes 3004000000 bytes"), "{errors}");
}

/// A generic verb that turns its type parameters round is followed with every type that they get.
///
/// REQ-TYPE-0038
#[test]
fn a_type_that_a_verb_makes_after_many_calls_of_itself_is_rejected() {
    let main = "struct Large { bytes: Array[u8, 1000000], }\n\
        verb turn[A, B, C, D](abs n: Int) {\n\
        if n > 0 { turn[B, C, D, A](n: abs n - 1); }\n    erg all = Array[A, 3000]();\n}\n\
        verb main() {\n    turn[u8, u16, u32, Large](n: abs 3);\n}\n";
    let (accepted, errors) = check(main);
    assert!(!accepted && errors.contains("error[E1170] at 7:5"), "{errors}");
    assert!(errors.contains("`Array[Large,3000]` that `turn` makes takes 3000000000"), "{errors}");
}

/// The size of a type is computed once, however many ways lead to it: each of these enums has
/// three variants that hold the one before.
///
/// REQ-TYPE-0038
#[test]
fn the_check_and_the_build_do_not_grow_with_the_nesting_of_types() {
    let mut main = "enum E0 { A(Int), B, }\n".to_owned();
    for level in 1..40 {
        let held = format!("E{}", level - 1);
        main += &format!("enum E{level} {{ V0({held}), V1({held}), V2({held}), }}\n");
    }
    main += "verb main() -> Int {\n    erg o = Option[E39].None;\n    \
        return case abs o { Option.Some(_) => 1, Option.None => 0, };\n}\n";
    let (accepted, errors) = run(&["check"], &[("src/main.act", &main)]);
    assert!(accepted, "{errors}");
    if cfg!(any(feature = "llvm", feature = "cranelift")) {
        let arguments = ["build", "--emit", "obj", "-o", "main.o"];
        let (accepted, errors) = run(&arguments, &[("src/main.act", &main)]);
        assert!(accepted, "{errors}");
    }
}

/// The largest value, a view of a type and a generic verb that is never given
/// a large type are accepted, and the largest value builds on every back end.
///
/// REQ-TYPE-0038
#[test]
fn the_largest_value_is_accepted() {
    let main = "struct Large { bytes: Array[u8, 2147483640], n: Int, }\n\
        struct Seen { abs large: Large, n: Int, }\n\
        verb rows[T](dat row: T) {\n    erg all = Array[T, 4000000000]();\n}\n\
        verb count(abs large: Large) -> Int { return large.n + (large.bytes[2147483639] as Int); }\n\
        verb main() -> Int {\n    return 0;\n}\n";
    let (accepted, errors) = check(main);
    assert!(accepted, "{errors}");
    for (backend, built) in
        [("llvm", cfg!(feature = "llvm")), ("cranelift", cfg!(feature = "cranelift"))]
    {
        if !built {
            continue;
        }
        let arguments = ["build", "--backend", backend, "--emit", "obj", "-o", "main.o"];
        let (accepted, errors) = run(&arguments, &[("src/main.act", main)]);
        assert!(accepted, "{backend}: {errors}");
    }
}
