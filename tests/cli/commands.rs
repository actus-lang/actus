use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[test]
fn build_command_writes_a_native_object() {
    let root = std::env::temp_dir().join(format!("actus-cli-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("o");
    fs::write(
        &input,
        "verb main() -> Int { erg left = 40; erg right = 2; return add(left: left, right: right); } verb add(erg left: Int, erg right: Int) -> Int { return left + right; }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let object = fs::read(&output).expect("read object");
    object::File::parse(object.as_slice()).expect("output should be a native object");
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn run_command_builds_and_executes_source() {
    let input = std::env::temp_dir().join(format!("actus-cli-run-{}.act", unique_suffix()));
    fs::write(&input, "verb main() -> Int { return 42; }\n").expect("write source");

    let result = run_with_args(vec!["run".to_owned(), input.display().to_string()].into_iter());

    assert_eq!(result, 42);
    let _ = fs::remove_file(input);
}

#[cfg(unix)]
#[test]
fn build_command_returns_zero_for_a_void_hosted_entry() {
    let root = std::env::temp_dir().join(format!("actus-cli-void-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, "verb main() -> Void { return; }\n").expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = Command::new(&output).status().expect("run Void executable");
    assert_eq!(status.code(), Some(0));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn built_in_print_of_a_string_prints_a_line() {
    let root = std::env::temp_dir().join(format!("actus-cli-print-string-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() { erg greeting: String = \"Hello\"; println(string: abs greeting); println(string: \"World\"); }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let execution = Command::new(&output).output().expect("run print executable");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"Hello\nWorld\n");
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_rejects_a_hosted_entry_without_an_integer_exit_status() {
    let root = std::env::temp_dir().join(format!("actus-cli-entry-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create test directory");
    for (return_type, body) in [("Result[Int, Int]", "return Ok(0);"), ("Bool", "return true;")] {
        let input = root.join("main.act");
        fs::write(&input, format!("verb main() -> {return_type} {{ {body} }}\n"))
            .expect("write source");

        let output = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().expect("utf-8 path"), "--emit", "exe", "-o"])
            .arg(root.join("main.bin"))
            .output()
            .expect("run actus build");

        assert_eq!(output.status.code(), Some(1), "`-> {return_type}` must not build");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!(
                "hosted entry verb `main` must return nothing or an integer exit status, found `{return_type}`"
            )),
            "unexpected diagnostic for `-> {return_type}`: {stderr}"
        );
        assert!(!root.join("main.bin").exists(), "`-> {return_type}` left an executable");
    }
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn check_command_names_the_fix_for_a_verb_value_without_return() {
    let root = std::env::temp_dir().join(format!("actus-cli-no-return-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create test directory");
    let input = root.join("main.act");
    fs::write(
        &input,
        "verb pick(erg v: Int) -> Int {\n    v + 1\n}\nverb main() -> Int { erg v = 1; return pick(v: v); }\n",
    )
    .expect("write source");

    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", input.to_str().expect("utf-8 path")])
        .output()
        .expect("run actus check");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[E0003]"), "unexpected diagnostic: {stderr}");
    assert!(
        stderr.contains(
            "expected `;` after this expression; a verb returns a value with `return`, as in `return <expression>;`"
        ),
        "unexpected diagnostic: {stderr}"
    );
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn build_command_links_an_executable() {
    let root = std::env::temp_dir().join(format!("actus-cli-exe-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg left = 40; erg right = 2; return add(left: left, right: right); } verb add(erg left: Int, erg right: Int) -> Int { return left + right; }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "--release".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    assert!(!output.with_extension("o").exists());
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_unary_and_grouped_expression() {
    let root = std::env::temp_dir().join(format!("actus-cli-expression-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, "verb main() -> Int { return -(2 + 3) * -4; }\n").expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(20));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_nested_scalar_scope_and_drop() {
    let root = std::env::temp_dir().join(format!("actus-cli-scope-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg value = 41; { abs view = ref value; } drop(value); return 42; }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_unwinds_borrow_scope_on_early_return() {
    let root = std::env::temp_dir().join(format!("actus-cli-borrow-return-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg value = 41; { abs view = ref value; return view + 1; } }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_scalar_dat_transfer_without_duplicate_cleanup() {
    let root = std::env::temp_dir().join(format!("actus-cli-dat-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg value = 41; return consume(value: value); } verb consume(dat value: Int) -> Int { return value + 1; }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_loop_break_control_flow() {
    let root = std::env::temp_dir().join(format!("actus-cli-loop-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, "verb main() -> Int { loop { break; } return 42; }\n").expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_resolves_break_inside_case_to_the_enclosing_loop() {
    let root = std::env::temp_dir().join(format!("actus-cli-case-loop-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg flag = 1; loop { case flag { 1 => { break; }, _ => { continue; }, }; } return 42; }\n",
    )
    .expect("write source");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_resolves_return_inside_case_to_the_enclosing_verb() {
    let root = std::env::temp_dir().join(format!("actus-cli-case-return-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { case 1 { 1 => { return 42; }, _ => { return 0; }, }; return 1; }\n",
    )
    .expect("write source");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_resolves_continue_inside_case_to_the_enclosing_loop() {
    let root = std::env::temp_dir().join(format!("actus-cli-case-continue-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg flag = 1; loop { case flag { 1 => { flag += 1; continue; }, _ => { break; }, }; } return flag; }\n",
    )
    .expect("write source");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(2));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_unsigned_relational_comparison() {
    let root = std::env::temp_dir().join(format!("actus-cli-relational-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg left: u8 = 7; erg right: u8 = 7; return case left >= right { true => 0, _ => 1, }; }\n",
    )
    .expect("write source");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(0));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_if_else_control_flow() {
    let root = std::env::temp_dir().join(format!("actus-cli-if-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg ready = 0; if ready == 1 { println(int: 1); } else { println(int: 42); }; return 0; }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(0));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_statement_if_break_inside_a_loop() {
    let root = std::env::temp_dir().join(format!("actus-cli-if-break-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, "verb main() -> Int { loop { if 1 == 1 { break; } } return 42; }\n")
        .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_signed_relational_comparison() {
    let root =
        std::env::temp_dir().join(format!("actus-cli-signed-relational-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg left: i8 = -3; erg right: i8 = 2; return case left < right { true => 0, _ => 1, }; }\n",
    )
    .expect("write source");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(0));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_float_relational_comparison() {
    let root = std::env::temp_dir().join(format!("actus-cli-float-relational-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg left: f32 = 1.5; erg right: f32 = 2.5; return case left <= right { true => 0, _ => 1, }; }\n",
    )
    .expect("write source");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(0));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_executes_return_from_loop_body() {
    let root = std::env::temp_dir().join(format!("actus-cli-loop-return-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, "verb main() -> Int { loop { return 42; } }\n").expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_preserves_loop_carried_binding_values() {
    let root = std::env::temp_dir().join(format!("actus-cli-loop-ssa-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "verb main() -> Int { erg value = 0; loop { value = 1; break; } return value; }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(1));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn build_command_links_external_c_symbols() {
    let root = std::env::temp_dir().join(format!("actus-cli-external-c-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(
        &input,
        "unsafe extern \"C\" verb rand() -> Int; verb main() -> Int { rand(); return 42; }\n",
    )
    .expect("write source");

    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[test]
fn check_command_rejects_semantically_invalid_source() {
    let input = std::env::temp_dir().join(format!("actus-cli-check-{}.act", unique_suffix()));
    fs::write(&input, "verb main() { inspect(missing); }\n").expect("write source");

    let result = run_with_args(vec!["check".to_owned(), input.display().to_string()].into_iter());

    assert_eq!(result, 1);
    let _ = fs::remove_file(input);
}

#[test]
fn top_level_help_flags_succeed() {
    assert_eq!(run_with_args(vec!["--help".to_owned()].into_iter()), 0);
    assert_eq!(run_with_args(vec!["-h".to_owned()].into_iter()), 0);
}

#[test]
fn build_help_does_not_require_an_input_file() {
    let result = run_with_args(vec!["build".to_owned(), "--help".to_owned()].into_iter());

    assert_eq!(result, 0);
}

#[test]
fn unknown_command_help_returns_an_error() {
    let result = run_with_args(vec!["unknown".to_owned(), "--help".to_owned()].into_iter());

    assert_eq!(result, 2);
}
