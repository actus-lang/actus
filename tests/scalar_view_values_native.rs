//! A view or a loan of a scalar is a value (ADR-0126, bug #268): returned,
//! bound to an owner and handed to a `dat` parameter, it is a copy of the
//! word, and an `ins` loan still writes through to the caller. The program runs
//! on every back end that is built in.
#![cfg(unix)]

use std::fs;
use std::process::Command;

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

const PROGRAM: &str = r#""""Bumps and returns the lent value."""
verb bump(ins v: Int) -> Int {
    v += 1;
    return v;
}

"""Takes a value of its own."""
verb take(dat v: Int) -> Int {
    return v * 10;
}

"""Bumps, binds and hands over the lent value."""
verb relay(ins v: Int) -> Int {
    v += 1;
    erg copy_of = v;
    return take(v: v) + copy_of;
}

"""Binds, hands over and returns an observed value."""
verb observe(abs v: Int) -> Int {
    erg own = v;
    return take(v: v) + own + v;
}

"""Returns a local view of a scalar."""
verb local() -> Int {
    erg x = 5;
    abs y = ref x;
    return y;
}

"""Prints what the verbs return and exits with the caller's value."""
verb main() -> Int {
    erg x = 3;
    erg a = bump(v: ins x);
    erg b = relay(v: ins x);
    erg c = observe(v: abs x);
    println(int: a);
    println(int: b);
    println(int: c);
    println(int: local());
    return x;
}
"#;

/// REQ-COPY-0031, BUG-0268
#[test]
fn a_scalar_view_or_loan_is_read_as_a_value_on_every_backend() {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-scalar-view-values-{backend}-{}", std::process::id()));
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, PROGRAM).expect("write program");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .output()
            .expect("start the build");
        assert!(build.status.success(), "{backend}: {}", String::from_utf8_lossy(&build.stderr));
        let run = Command::new(&binary).output().expect("run the program");
        assert_eq!(String::from_utf8_lossy(&run.stdout), "4\n55\n60\n5\n", "{backend}");
        assert_eq!(run.status.code(), Some(5), "{backend}: the loans wrote through");
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
    }
}
