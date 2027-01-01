//! What the actions on scalars do when the program runs: operators, casts, choices, loops, calls,
//! words that are lent, and the console. Each program is made by both lowerings, from the syntax
//! tree and from MIRA (ADR-0148, step M3), on every back end that is built in.
#![cfg(all(unix, debug_assertions))]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const BACKENDS: &[&str] = &[
    #[cfg(feature = "llvm")]
    "llvm",
    #[cfg(feature = "cranelift")]
    "cranelift",
];

/// The lowerings, by the value of `ACTUS_LOWERING`.
const LOWERINGS: [&str; 2] = ["ast", "mira"];

/// A number no other call in this test process has used, so that tests that run in parallel never
/// share a file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// What a program does.
struct Done {
    stdout: String,
    stderr: String,
    exit: Option<i32>,
}

/// Runs `binary`. A program that does not end within a minute is stopped.
fn ended(binary: &PathBuf) -> Output {
    let output = |name: &str| fs::File::create(binary.with_extension(name)).expect("output");
    let mut child = Command::new(binary)
        .stdout(output("out"))
        .stderr(output("err"))
        .spawn()
        .expect("start the program");
    let limit = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait for the program") {
            break status;
        }
        if Instant::now() > limit {
            child.kill().expect("stop the program");
            child.wait().expect("end the program");
            panic!("{} does not end", binary.display());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let read = |name: &str| {
        let path = binary.with_extension(name);
        let bytes = fs::read(&path).expect("read the output");
        let _ = fs::remove_file(path);
        bytes
    };
    Output { status, stdout: read("out"), stderr: read("err") }
}

fn run(source: &str, backend: &str, lowering: &str) -> Done {
    let root = std::env::temp_dir()
        .join(format!("actus-scalars-{backend}-{lowering}-{}", unique_suffix()));
    let (input, binary) = (root.with_extension("act"), root.with_extension("bin"));
    fs::write(&input, source).expect("write the program");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .env("ACTUS_LOWERING", lowering)
        .output()
        .expect("start the build");
    let _ = fs::remove_file(&input);
    let report = String::from_utf8_lossy(&build.stderr);
    assert!(build.status.success(), "{lowering} on {backend}: {report}");
    let output = ended(&binary);
    let _ = fs::remove_file(&binary);
    let _ = fs::remove_file(root.with_extension("symbols"));
    Done {
        stdout: String::from_utf8(output.stdout).expect("text"),
        stderr: String::from_utf8(output.stderr).expect("text"),
        exit: output.status.code(),
    }
}

/// Checks that `source` writes `expected`, and nothing as an error, and ends with 0.
fn assert_writes(source: &str, expected: &str) {
    for backend in BACKENDS {
        for lowering in LOWERINGS {
            let done = run(source, backend, lowering);
            let found = (done.stdout.as_str(), done.stderr.as_str(), done.exit);
            assert_eq!(found, (expected, "", Some(0)), "{lowering} on {backend}");
        }
    }
}

/// Checks that a program that writes `1` and then does `actions` is stopped with `reason` at the
/// operator `operator`.
fn assert_stops(actions: &str, reason: &str, operator: &str) {
    let line = format!("println(int: 1); {actions}");
    let column = line.find(operator).expect("the operator is written") + 1;
    let source = format!("verb main() {{\n{line}\n}}\n");
    for backend in BACKENDS {
        for lowering in LOWERINGS {
            let Done { stdout, stderr, exit } = run(&source, backend, lowering);
            assert_eq!((stdout.as_str(), exit), ("1\n", Some(101)), "{lowering} on {backend}");
            let begins = stderr.starts_with(&format!("error: {reason} at "));
            let ends = stderr.ends_with(&format!(":2:{column}\n"));
            assert!(begins && ends, "{lowering} on {backend}: {stderr}");
        }
    }
}

/// REQ-CG-0117
#[test]
fn an_operator_gives_the_number_of_its_type() {
    let source = "verb main() {
    erg small: i8 = -128;
    println(int: small +% -1);
    println(int: small -| 1);
    println(int: -%small);
    erg odd: u7 = 100;
    println(int: odd +% 60);
    println(int: odd +| 60);
    println(int: ~odd);
    erg number = -17;
    println(int: number / 5);
    println(int: number % 5);
    println(int: number >> 2);
    erg bits: u32 = 240;
    println(int: (bits ^ 255) | (bits << 4) & 1023);
    println(bool: !(number < 0) || number == -17 && bits >= 240);
}
";
    assert_writes(source, "127\n-128\n-128\n32\n127\n27\n-3\n-2\n-5\n783\ntrue\n");
}

/// REQ-CG-0074
#[test]
fn a_number_of_more_than_64_bits_is_whole() {
    let source = "verb main() {
    erg wide: u128 = 340282366920938463463374607431768211455;
    erg low: i128 = -170141183460469231731687303715884105728;
    println(int: (wide >> 100) as u64);
    println(int: (low >> 90) as i64);
    println(bool: wide == 340282366920938463463374607431768211455);
    println(bool: low + 1 == -170141183460469231731687303715884105727);
}
";
    assert_writes(source, "268435455\n-137438953472\ntrue\ntrue\n");
}

/// REQ-CG-0117
#[test]
fn a_float_is_compared_and_negated() {
    let source = "verb least(erg one: f32, erg other: f32) -> f32 {
    return if one < other { one } else { other };
}
verb main() {
    erg tenth: f32 = 0.1;
    erg zero: f64 = 0.0;
    println(bool: least(one: tenth, other: -tenth) == -0.1f32);
    println(bool: -zero == zero);
    println(bool: -zero < zero);
    println(bool: zero >= -1.5);
}
";
    assert_writes(source, "true\ntrue\nfalse\ntrue\n");
}

/// REQ-CG-0118
#[test]
fn every_way_brings_the_value_of_a_participant() {
    let source = "verb collatz(erg start: u64) -> u64 {
    erg value = start;
    erg steps: u64 = 0;
    loop {
        if value == 1 { break; }
        steps += 1;
        if value % 2 == 0 { value = value / 2; continue; }
        value = value * 3 + 1;
    }
    return steps;
}
verb main() {
    erg sum = 0;
    for erg outer in 0..4 {
        for erg inner in 0..10 {
            if inner > outer { break; }
            if inner == 1 { continue; }
            sum = sum + outer * 10 + inner;
        }
    }
    println(int: sum);
    println(int: collatz(start: 27));
    erg name = if sum > 100 { \"large\" } else { \"small\" };
    println(string: name);
}
";
    assert_writes(source, "147\n111\nlarge\n");
}

/// REQ-CG-0119
#[test]
fn what_a_callee_does_to_a_lent_word_comes_back() {
    let source = "verb raise(ins number: Int, ins flag: Bool, erg limit: Int) -> Int {
    if number >= limit { flag = true; return 0; }
    number = number + 1;
    return number * 2;
}
verb rename(ins name: String, abs other: String) {
    name = other;
}
verb twice(ins number: Int) {
    erg flag = false;
    raise(number: ins number, flag: ins flag, limit: 9);
    raise(number: ins number, flag: ins flag, limit: 9);
    if flag { number = -1; }
}
verb main() {
    erg number = 5;
    erg flag = false;
    println(int: raise(number: ins number, flag: ins flag, limit: 6));
    println(bool: flag);
    println(int: raise(number: ins number, flag: ins flag, limit: 6));
    println(bool: flag);
    println(int: number);
    twice(number: ins number);
    println(int: number);
    twice(number: ins number);
    println(int: number);
    erg name = \"one\";
    rename(name: ins name, other: \"two\");
    println(string: name);
}
";
    assert_writes(source, "12\nfalse\n0\ntrue\n6\n8\n-1\ntwo\n");
}

/// REQ-STD-0001, REQ-STD-0010, REQ-STD-0026
#[test]
fn the_console_gets_the_value_in_every_form() {
    let source = "verb main() {
    erg byte: u8 = 200;
    erg wide: u64 = 18446744073709551615;
    erg low: i64 = -9223372036854775808;
    print(int: byte);
    print(string: \",\");
    print(value: low);
    print(format: \"<{}>\", int: wide);
    print(bool: true);
    println(value: wide);
    println(format: \"at {}\", int: byte);
    println(format: \"is {}\", bool: byte == 200);
    println(value: \"end\");
    flush();
}
";
    let expected = "200,-9223372036854775808<18446744073709551615>true18446744073709551615\n\
                    at 200\nis true\nend\n";
    assert_writes(source, expected);
}

/// REQ-CG-0117
#[test]
fn a_type_has_its_size_and_its_alignment() {
    let source = "struct Point { id: u8, at: i64, }
verb main() {
    println(int: size_of[u16]() + align_of[Int]());
    println(int: size_of[Point]());
    println(int: align_of[Point]());
}
";
    assert_writes(source, "6\n16\n8\n");
}

/// REQ-CG-0101, REQ-CG-0117
#[test]
fn an_operator_without_a_number_stops_the_program_where_it_is_written() {
    let overflow = "integer overflow";
    assert_stops("erg a = 2147483647; erg b = a + 1;", overflow, "a + 1");
    assert_stops("erg a: i16 = -32768; a = -a;", overflow, "-a;");
    assert_stops("erg a: u8 = 1; erg b: u8 = 0; a = a / b;", "division by zero", "a / b");
    assert_stops("erg a: u8 = 1; a = a << a + 7;", "shift count out of range", "a << a");
    assert_stops("erg a = 300; erg b = a as u8;", "integer value out of range", "a as u8");
}

/// REQ-CG-0110
#[test]
fn a_loop_ends_after_the_largest_index() {
    let source = "verb main() {
    for erg index in 0..3 { println(int: index); index = 2147483647; }
}
";
    for backend in BACKENDS {
        let done = run(source, backend, "mira");
        assert_eq!((done.stdout.as_str(), done.exit), ("0\n", Some(0)), "{backend}");
    }
}
