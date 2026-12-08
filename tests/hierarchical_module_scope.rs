//! ADR-0110: directory modules see their own declarations, their ancestors'
//! declarations, the exports of the children they open, and their own
//! imports. Imports of the unit's own modules bind to the loaded unit.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, sources: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-hierarchical-scope-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create hierarchical scope fixture");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"scope-{name}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n"
        ),
    )
    .expect("write hierarchical scope manifest");
    fs::write(root.join("Actus.lock"), "lockfile_version = 4\nruntime = \"core\"\npackage = []\n")
        .expect("write hierarchical scope lockfile");
    for (path, source) in sources {
        let path = root.join("src").join(path);
        fs::create_dir_all(path.parent().expect("source parent")).expect("create source directory");
        fs::write(path, source).expect("write hierarchical scope source");
    }
    root
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn check_build_run(root: &Path) -> Option<i32> {
    let check = actus(root, &["check", "--strict", "src/main.act"]);
    assert!(check.status.success(), "check stderr: {}", stderr(&check));
    let build =
        actus(root, &["build", "--strict", "--emit", "exe", "-o", "main.bin", "src/main.act"]);
    assert!(build.status.success(), "build stderr: {}", stderr(&build));
    Command::new(root.join("main.bin")).output().expect("run built executable").status.code()
}

/// `check` and `build` both reject the fixture with E1119 and `expected`.
fn assert_scope_error(root: &Path, expected: &str) {
    for command in [
        vec!["check", "--strict", "src/main.act"],
        vec!["build", "--strict", "--emit", "exe", "-o", "main.bin", "src/main.act"],
    ] {
        let output = actus(root, &command);
        assert!(!output.status.success(), "{} accepted an out-of-scope reference", command[0]);
        let stderr = stderr(&output);
        assert!(stderr.contains("E1119"), "{} stderr: {stderr}", command[0]);
        assert!(stderr.contains(expected), "{} stderr: {stderr}", command[0]);
        assert!(!stderr.contains("internal compiler error"), "{stderr}");
    }
}

const MAIN: &str = "import { open pkg };\n\
     \"\"\"Entry point that builds a four-element Holder, passes it to train and returns the trained result minus 4.\"\"\"\nverb main() -> Int {\n\
     erg small: Holder[4] = Holder[4] { values: Array[u32, 4](), };\n\
     return train(holder: ins small) as Int - 4;\n}\n";

const LAYOUT: [(&str, &str); 2] = [
    (
        "pkg/layout/layout.act",
        "\"\"\"Re-export the shape module declarations for the fixture project.\"\"\" open shape;\n",
    ),
    (
        "pkg/layout/shape.act",
        "\"\"\"Fixed-capacity holder of N unsigned values for the scope fixture.\"\"\" open struct Holder[N: Usize] { \"\"\"The owned value array of the holder.\"\"\" erg values: Array[u32, N], }\n",
    ),
];

fn r2_sources(count_imports: &str, helper_imports: &str) -> Vec<(&'static str, String)> {
    vec![
        ("main.act", MAIN.to_owned()),
        ("pkg/pkg.act", "\"\"\"Re-export the layout module declarations for the fixture project.\"\"\" open layout;\n\"\"\"Re-export the runtime module declarations for the fixture project.\"\"\" open runtime;\n".to_owned()),
        (LAYOUT[0].0, LAYOUT[0].1.to_owned()),
        (LAYOUT[1].0, LAYOUT[1].1.to_owned()),
        ("pkg/runtime/runtime.act", "\"\"\"Re-export the count module declarations for the fixture project.\"\"\" open count;\n\"\"\"Re-export the training module declarations for the fixture project.\"\"\" open training;\n".to_owned()),
        (
            "pkg/runtime/count.act",
            format!(
                "{count_imports}\"\"\"Borrow the holder through an exclusive ins loan and return its capacity N as an unsigned value.\"\"\" open verb count[N: Usize](ins holder: Holder[N]) -> u32 {{ return N as u32; }}\n"
            ),
        ),
        ("pkg/runtime/training/training.act", "\"\"\"Re-export the helper module declarations for the fixture project.\"\"\" open helper;\n".to_owned()),
        (
            "pkg/runtime/training/helper.act",
            format!(
                "import {{ pkg::runtime, {helper_imports} }};\n\
                 \"\"\"Loan the holder through ins to the runtime count verb and return the capacity value it reports.\"\"\" open verb train[N: Usize](ins holder: Holder[N]) -> u32 {{ return runtime::count(holder: ins holder); }}\n"
            ),
        ),
    ]
}

fn borrowed<'a>(sources: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    sources.iter().map(|(path, source)| (*path, source.as_str())).collect()
}

/// Phase 53 R2: an import of an ancestor module inside a unit must not load a
/// second, incomplete unit. With the sibling-directory imports that ADR-0110
/// requires, the const-generic struct resolves and the program runs.
#[test]
fn import_of_an_ancestor_module_binds_to_the_loaded_unit() {
    let sources = r2_sources("import { open pkg::layout };\n", "open pkg::layout");
    let root = project("ancestor-import", &borrowed(&sources));
    assert_eq!(check_build_run(&root), Some(0));
    fs::remove_dir_all(root).expect("remove ancestor-import fixture");
}

#[test]
fn sibling_directory_declaration_requires_an_import() {
    let sources = r2_sources("", "open pkg::layout");
    let root = project("sibling-without-import", &borrowed(&sources));
    assert_scope_error(
        &root,
        "`Holder` is declared in module `pkg::layout`, which is not in scope of module `pkg::runtime`",
    );
    fs::remove_dir_all(root).expect("remove sibling-without-import fixture");
}

#[test]
fn imports_are_not_inherited_by_child_modules() {
    let sources = r2_sources("import { open pkg::layout };\n", "");
    let root = project("import-not-inherited", &borrowed(&sources));
    assert_scope_error(&root, "not in scope of module `pkg::runtime::training`");
    fs::remove_dir_all(root).expect("remove import-not-inherited fixture");
}

#[test]
fn child_module_sees_private_ancestor_declarations() {
    let root = project(
        "ancestor-private",
        &[
            (
                "main.act",
                "import { open pkg };\n\"\"\"Entry point that returns the result of run, a u32, as Int minus 7.\"\"\"\nverb main() -> Int { return run() as Int - 7; }\n",
            ),
            (
                "pkg/pkg.act",
                "\"\"\"Re-export the base module declarations for the fixture project.\"\"\" open base;\n\"\"\"Re-export the worker module declarations for the fixture project.\"\"\" open worker;\n",
            ),
            (
                "pkg/base.act",
                "\"\"\"Returns the u32 constant 7.\"\"\"\nverb seven() -> u32 { return 7u32; }\n",
            ),
            (
                "pkg/worker/worker.act",
                "\"\"\"Re-export the job module declarations for the fixture project.\"\"\" open job;\n",
            ),
            (
                "pkg/worker/job.act",
                "\"\"\"Return the unsigned 32-bit value that the private ancestor verb seven reports.\"\"\" open verb run() -> u32 { return seven(); }\n",
            ),
        ],
    );
    assert_eq!(check_build_run(&root), Some(0));
    fs::remove_dir_all(root).expect("remove ancestor-private fixture");
}

#[test]
fn parent_module_cannot_use_a_private_child_declaration() {
    let root = project(
        "private-child",
        &[
            (
                "main.act",
                "import { open pkg };\n\"\"\"Entry point that returns the result of run, a u32, as Int.\"\"\"\nverb main() -> Int { return run() as Int; }\n",
            ),
            (
                "pkg/pkg.act",
                "\"\"\"Re-export the entry module declarations for the fixture project.\"\"\" open entry;\n\"\"\"Re-export the worker module declarations for the fixture project.\"\"\" open worker;\n",
            ),
            ("pkg/entry.act", "open verb run() -> u32 { return hidden(); }\n"),
            (
                "pkg/worker/worker.act",
                "\"\"\"Re-export the job module declarations for the fixture project.\"\"\" open job;\n",
            ),
            (
                "pkg/worker/job.act",
                "\"\"\"Returns the u32 constant 0; the test checks that the verb stays hidden from other modules.\"\"\"\nverb hidden() -> u32 { return 0u32; }\n",
            ),
        ],
    );
    assert_scope_error(&root, "`hidden` is private to child module `pkg::worker`");
    fs::remove_dir_all(root).expect("remove private-child fixture");
}

#[test]
fn parent_module_uses_the_exports_of_an_opened_child() {
    let root = project(
        "opened-child",
        &[
            (
                "main.act",
                "import { open pkg };\n\"\"\"Entry point that returns the result of run, a u32, as Int minus 3.\"\"\"\nverb main() -> Int { return run() as Int - 3; }\n",
            ),
            (
                "pkg/pkg.act",
                "\"\"\"Re-export the entry module declarations for the fixture project.\"\"\" open entry;\n\"\"\"Re-export the worker module declarations for the fixture project.\"\"\" open worker;\n",
            ),
            (
                "pkg/entry.act",
                "\"\"\"Return the unsigned 32-bit value that the opened child verb three reports.\"\"\" open verb run() -> u32 { return three(); }\n",
            ),
            (
                "pkg/worker/worker.act",
                "\"\"\"Re-export the job module declarations for the fixture project.\"\"\" open job;\n",
            ),
            (
                "pkg/worker/job.act",
                "\"\"\"Return the unsigned 32-bit value 3 for the parent module fixture.\"\"\" open verb three() -> u32 { return 3u32; }\n",
            ),
        ],
    );
    assert_eq!(check_build_run(&root), Some(0));
    fs::remove_dir_all(root).expect("remove opened-child fixture");
}

#[test]
fn qualified_call_through_an_unimported_binding_is_rejected() {
    let root = project(
        "binding-not-inherited",
        &[
            (
                "main.act",
                "import { open pkg };\n\"\"\"Entry point that returns the result of run, a u32, as Int minus 5.\"\"\"\nverb main() -> Int { return run() as Int - 5; }\n",
            ),
            ("pkg/pkg.act", "open entry;\nopen worker;\nopen tools;\n"),
            (
                "pkg/entry.act",
                "import { pkg::tools };\nopen verb run() -> u32 { return tools::five(); }\n",
            ),
            ("pkg/tools/tools.act", "open five;\n"),
            ("pkg/tools/five.act", "open verb five() -> u32 { return 5u32; }\n"),
            (
                "pkg/worker/worker.act",
                "\"\"\"Re-export the job module declarations for the fixture project.\"\"\" open job;\n",
            ),
            ("pkg/worker/job.act", "open verb six() -> u32 { return tools::five() + 1u32; }\n"),
        ],
    );
    assert_scope_error(&root, "imported by module `pkg`, not by `pkg::worker`");
    fs::remove_dir_all(root).expect("remove binding-not-inherited fixture");
}

fn nested_job_sources(job: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "main.act",
            "import { open pkg };\n\"\"\"Entry point that returns the result of run, a u32, as Int minus 7.\"\"\"\nverb main() -> Int { return run() as Int - 7; }\n",
        ),
        (
            "pkg/pkg.act",
            "\"\"\"Re-export the base module declarations for the fixture project.\"\"\" open base;\n\"\"\"Re-export the worker module declarations for the fixture project.\"\"\" open worker;\n",
        ),
        (
            "pkg/base.act",
            "\"\"\"Returns the u32 constant 7.\"\"\"\nverb seven() -> u32 { return 7u32; }\n",
        ),
        (
            "pkg/worker/worker.act",
            "\"\"\"Re-export the job module declarations for the fixture project.\"\"\" open job;\n",
        ),
        ("pkg/worker/job.act", job),
    ]
}

#[test]
fn checking_a_nested_module_file_alone_sees_the_ancestor_declarations() {
    let job = "\"\"\"Return the unsigned 32-bit value that the private ancestor verb seven reports.\"\"\" open verb run() -> u32 { return seven(); }\n";
    let root = project("nested-file-check", &nested_job_sources(job));
    for file in ["src/pkg/worker/job.act", "src/pkg/worker/worker.act", "src/pkg/base.act"] {
        let output = actus(&root, &["check", file]);
        assert!(output.status.success(), "check {file} stderr: {}", stderr(&output));
    }
    fs::remove_dir_all(root).expect("remove nested-file-check fixture");
}

#[test]
fn checking_a_nested_module_file_alone_still_rejects_an_unknown_name() {
    let job = "\"\"\"Return the unsigned 32-bit value that an unknown verb reports.\"\"\" open verb run() -> u32 { return missing(); }\n";
    let root = project("nested-file-reject", &nested_job_sources(job));
    let output = actus(&root, &["check", "src/pkg/worker/job.act"]);
    assert!(!output.status.success(), "an unknown verb was accepted");
    assert!(stderr(&output).contains("missing"), "{}", stderr(&output));
    fs::remove_dir_all(root).expect("remove nested-file-reject fixture");
}

const SEVEN_FACADE: &str =
    "\"\"\"Re-export the seven module declarations for the fixture project.\"\"\" open f;\n";
const SEVEN_VERB: &str = "\"\"\"Returns the Int constant 7 and cannot fail.\"\"\" open verb seven() -> Int { return 7; }\n";
const MAIN_VIA_B: &str = "import { b };\n\"\"\"Entry point that exits with the value that module b computes.\"\"\"\nverb main() -> Int { return b::via_b(); }\n";

/// A unit `b` whose file `g.act` is `g`, importing the unit `a`, which exports
/// `seven`; `main` reaches `b` through its own plain import.
fn plain_import_project(name: &str, g: &str) -> PathBuf {
    project(
        name,
        &[
            ("main.act", MAIN_VIA_B),
            ("a/a.act", SEVEN_FACADE),
            ("a/f.act", SEVEN_VERB),
            (
                "b/b.act",
                "\"\"\"Re-export the g module declarations for the fixture project.\"\"\" open g;\n",
            ),
            ("b/g.act", g),
        ],
    )
}

fn via_b(import: &str, call: &str) -> String {
    format!(
        "{import}\n\"\"\"Returns the value of seven: takes no input and cannot fail.\"\"\" open verb via_b() -> Int {{ return {call}; }}\n"
    )
}

/// REQ-MOD-0001, REQ-MOD-0002, BUG-0176
#[test]
fn plain_import_brings_no_unqualified_name_into_a_non_root_module() {
    let root = plain_import_project("plain-import", &via_b("import { a };", "seven()"));
    assert_scope_error(
        &root,
        "`seven` is exported by module `a`, which module `b` imports without `open`; a plain import binds only the namespace `a`, so write `a::seven` or import it with `import { open a }`",
    );
    let output = actus(&root, &["check", "--strict", "src/main.act"]);
    let failing_file = Path::new("src").join("b").join("g.act").display().to_string();
    assert!(stderr(&output).contains(&failing_file), "{}", stderr(&output));
    fs::remove_dir_all(root).expect("remove plain-import fixture");
}

/// REQ-MOD-0001, REQ-MOD-0002, BUG-0176
#[test]
fn plain_import_brings_no_unqualified_type_into_a_non_root_module() {
    let sources = [
        ("main.act", MAIN_VIA_B),
        (
            "a/a.act",
            "\"\"\"Re-export the shape module declarations for the fixture project.\"\"\" open shape;\n",
        ),
        (
            "a/shape.act",
            "\"\"\"Holder of one Int for the plain import fixture.\"\"\" open struct Holder { \"\"\"The held value.\"\"\" erg held: Int, }\n",
        ),
        (
            "b/b.act",
            "\"\"\"Re-export the g module declarations for the fixture project.\"\"\" open g;\n",
        ),
        (
            "b/g.act",
            "import { a };\n\"\"\"Returns zero: takes no input and cannot fail.\"\"\" open verb via_b() -> Int { erg holder: Holder = Holder { held: 0, }; return holder.held; }\n",
        ),
    ];
    let root = project("plain-import-type", &sources);
    assert_scope_error(
        &root,
        "`Holder` is exported by module `a`, which module `b` imports without `open`",
    );
    fs::remove_dir_all(root).expect("remove plain-import-type fixture");
}

/// REQ-MOD-0001
#[test]
fn plain_import_still_allows_the_qualified_call() {
    let root =
        plain_import_project("plain-import-qualified", &via_b("import { a };", "a::seven()"));
    assert_eq!(check_build_run(&root), Some(7));
    fs::remove_dir_all(root).expect("remove plain-import-qualified fixture");
}

/// REQ-MOD-0003
#[test]
fn open_import_brings_the_exports_into_the_unqualified_scope() {
    let root = plain_import_project("open-import", &via_b("import { open a };", "seven()"));
    assert_eq!(check_build_run(&root), Some(7));
    fs::remove_dir_all(root).expect("remove open-import fixture");
}

/// REQ-MOD-0003
#[test]
fn selecting_import_brings_the_selected_name_into_the_unqualified_scope() {
    let root =
        plain_import_project("selecting-import", &via_b("import { a { seven } };", "seven()"));
    assert_eq!(check_build_run(&root), Some(7));
    fs::remove_dir_all(root).expect("remove selecting-import fixture");
}

/// REQ-MOD-0001, REQ-MOD-0003
#[test]
fn selecting_import_of_another_name_opens_nothing_else() {
    let root =
        plain_import_project("selecting-other", &via_b("import { a { other } };", "seven()"));
    // `a` exports `other` too, so the selection names one of its exports.
    fs::write(
        root.join("src/a/f.act"),
        format!(
            "{SEVEN_VERB}\"\"\"Returns the Int constant 8 and cannot fail.\"\"\" open verb other() -> Int {{ return 8; }}\n"
        ),
    )
    .expect("write the second export of a");
    assert_scope_error(
        &root,
        "`seven` is exported by module `a`, which module `b` imports without `open`",
    );
    fs::remove_dir_all(root).expect("remove selecting-other fixture");
}

fn nested_plain_import_project(name: &str, import: &str, call: &str) -> PathBuf {
    project(
        name,
        &[
            ("main.act", MAIN_VIA_B),
            ("a/a.act", SEVEN_FACADE),
            ("a/f.act", SEVEN_VERB),
            (
                "b/b.act",
                "\"\"\"Re-export the g module declarations for the fixture project.\"\"\" open g;\n\"\"\"Re-export the child module declarations for the fixture project.\"\"\" open child;\n",
            ),
            (
                "b/g.act",
                "\"\"\"Returns the value of seven through the child module: takes no input and cannot fail.\"\"\" open verb via_b() -> Int { return step(); }\n\"\"\"Returns the Int constant 1 for the child module: takes no input and cannot fail.\"\"\" verb one() -> Int { return 1; }\n",
            ),
            (
                "b/child/child.act",
                "\"\"\"Re-export the h module declarations for the fixture project.\"\"\" open h;\n",
            ),
            (
                "b/child/h.act",
                &format!(
                    "{import}\n\"\"\"Returns the value of seven plus one minus one: takes no input and cannot fail.\"\"\" open verb step() -> Int {{ return {call}; }}\n"
                ),
            ),
        ],
    )
}

/// REQ-MOD-0001, REQ-MOD-0002, BUG-0176
#[test]
fn plain_import_opens_nothing_in_a_child_directory_module() {
    let root = nested_plain_import_project("nested-plain", "import { a };", "seven()");
    assert_scope_error(&root, "which module `b::child` imports without `open`");
    fs::remove_dir_all(root).expect("remove nested-plain fixture");
}

/// REQ-MOD-0001, REQ-MOD-0003
#[test]
fn child_directory_module_keeps_ancestor_names_next_to_a_plain_import() {
    let root = nested_plain_import_project(
        "nested-ancestor",
        "import { a };",
        "a::seven() + one() - one()",
    );
    assert_eq!(check_build_run(&root), Some(7));
    fs::remove_dir_all(root).expect("remove nested-ancestor fixture");
}

/// A role method called with `self` is dispatched by the role of the
/// receiver; a plain import neither brings it in nor takes it away.
///
/// REQ-MOD-0004
#[test]
fn plain_import_does_not_affect_a_role_method_call() {
    let sources = [
        ("main.act", MAIN_VIA_B),
        (
            "a/a.act",
            "\"\"\"Re-export the speaker module declarations for the fixture project.\"\"\" open speaker;\n",
        ),
        (
            "a/speaker.act",
            "\"\"\"Role of the values that report an Int.\"\"\" open role Speaker {\n    \"\"\"Reports the held Int: reads the receiver only and cannot fail.\"\"\"\n    verb say(abs self: Self) -> Int;\n}\n\"\"\"Holder of one Int for the role fixture.\"\"\" open struct Voice { \"\"\"The held value.\"\"\" erg held: Int, }\n\"\"\"Reports the held Int of a Voice.\"\"\" open perform Speaker for Voice {\n    \"\"\"Returns the held Int: reads the receiver only and cannot fail.\"\"\"\n    verb say(abs self: Voice) -> Int { return self.held; }\n}\n\"\"\"Free verb that shares the role method name: returns its argument unchanged.\"\"\" open verb say(dat fallback: Int) -> Int { return fallback; }\n",
        ),
        (
            "b/b.act",
            "\"\"\"Re-export the g module declarations for the fixture project.\"\"\" open g;\n",
        ),
        (
            "b/g.act",
            "import { a };\n\"\"\"Returns 7 through the role method: takes no input and cannot fail.\"\"\" open verb via_b() -> Int { erg voice: a::Voice = a::Voice { held: 7, }; return say(self: abs voice); }\n",
        ),
    ];
    let root = project("plain-import-role", &sources);
    assert_eq!(check_build_run(&root), Some(7));
    fs::remove_dir_all(root).expect("remove plain-import-role fixture");
}

/// A role `Speaker` with the method `say`, performed for `Voice`, and a free
/// verb `say` whose `self` takes a `Note`, which performs no role.
const SPEAKER: &str = "\"\"\"Role of the values that report an Int.\"\"\" open role Speaker {\n    \"\"\"Reports the held Int: reads the receiver only and cannot fail.\"\"\"\n    verb say(abs self: Self) -> Int;\n}\n\"\"\"Holder of one Int for the role fixture.\"\"\" open struct Voice { \"\"\"The held value.\"\"\" erg held: Int, }\n\"\"\"Holder of one Int that performs no role.\"\"\" open struct Note { \"\"\"The held value.\"\"\" erg held: Int, }\n\"\"\"Reports the held Int of a Voice.\"\"\" open perform Speaker for Voice {\n    \"\"\"Returns the held Int: reads the receiver only and cannot fail.\"\"\"\n    verb say(abs self: Voice) -> Int { return self.held; }\n}\n\"\"\"Free verb that shares the role method name: returns the held Int of a Note plus one, reads the receiver only and cannot fail.\"\"\" open verb say(abs self: Note) -> Int { return self.held + 1; }\n";

/// A unit `a` that exports a role `Speaker` with the method `say`, performed
/// for `Voice`, and a free verb `say` whose `self` takes a `Note`; the unit `b`
/// imports `a` without `open` and its verb `via_b` is `body`.
fn role_and_self_verb_project(name: &str, body: &str) -> PathBuf {
    project(
        name,
        &[
            ("main.act", MAIN_VIA_B),
            (
                "a/a.act",
                "\"\"\"Re-export the speaker module declarations for the fixture project.\"\"\" open speaker;\n",
            ),
            ("a/speaker.act", SPEAKER),
            (
                "b/b.act",
                "\"\"\"Re-export the g module declarations for the fixture project.\"\"\" open g;\n",
            ),
            (
                "b/g.act",
                &format!(
                    "import {{ a }};\n\"\"\"Returns the Int that `say` reports: takes no input and cannot fail.\"\"\" open verb via_b() -> Int {{ {body} }}\n"
                ),
            ),
        ],
    )
}

/// A call that passes `self` and resolves to a free verb is not a role
/// dispatch, even when a role declares a method of the same name: a plain
/// import does not bring the verb into the unqualified scope.
///
/// REQ-MOD-0004, REQ-MOD-0002, BUG-0177
#[test]
fn plain_import_rejects_a_free_verb_call_that_shares_a_role_method_name() {
    let root = role_and_self_verb_project(
        "plain-import-self-verb",
        "erg note: a::Note = a::Note { held: 7, }; return say(self: abs note);",
    );
    assert_scope_error(
        &root,
        "`say` is exported by module `a`, which module `b` imports without `open`; a plain import binds only the namespace `a`, so write `a::say` or import it with `import { open a }`",
    );
    fs::remove_dir_all(root).expect("remove plain-import-self-verb fixture");
}

/// The same name next to the free verb: the call whose receiver performs the
/// role resolves to the role method and stays a role dispatch.
///
/// REQ-MOD-0004, BUG-0177
#[test]
fn plain_import_keeps_a_role_method_call_next_to_a_free_verb_of_its_name() {
    let root = role_and_self_verb_project(
        "plain-import-role-next-to-verb",
        "erg voice: a::Voice = a::Voice { held: 7, }; return say(self: abs voice);",
    );
    assert_eq!(check_build_run(&root), Some(7));
    fs::remove_dir_all(root).expect("remove plain-import-role-next-to-verb fixture");
}

/// A unit `a` that exports [`SPEAKER`]; the module `p` imports `a` in its file
/// `h.act` and makes a `Note` and a `Voice`, and its child module `p::c`, which
/// writes no import, has the verb `via_c` with `body`.
fn inherited_role_and_self_verb_project(name: &str, body: &str) -> PathBuf {
    project(
        name,
        &[
            (
                "main.act",
                "import { p, p::c };\n\"\"\"Entry point that exits with the value that module p::c computes.\"\"\"\nverb main() -> Int { return c::via_c(); }\n",
            ),
            (
                "a/a.act",
                "\"\"\"Re-export the speaker module declarations for the fixture project.\"\"\" open speaker;\n",
            ),
            ("a/speaker.act", SPEAKER),
            (
                "p/p.act",
                "\"\"\"Re-export the h module declarations for the fixture project.\"\"\" open h;\n\"\"\"Re-export the child module declarations for the fixture project.\"\"\" open c;\n",
            ),
            (
                "p/h.act",
                "import { a };\n\"\"\"Returns a Note that holds 7: takes no input and cannot fail.\"\"\" open verb make_note() -> a::Note { return a::Note { held: 7, }; }\n\"\"\"Returns a Voice that holds 7: takes no input and cannot fail.\"\"\" open verb make_voice() -> a::Voice { return a::Voice { held: 7, }; }\n",
            ),
            (
                "p/c/c.act",
                "\"\"\"Re-export the f module declarations for the fixture project.\"\"\" open f;\n",
            ),
            (
                "p/c/f.act",
                &format!(
                    "\"\"\"Returns the Int that `say` reports: takes no input and cannot fail.\"\"\" open verb via_c() -> Int {{ {body} }}\n"
                ),
            ),
        ],
    )
}

/// A call that passes `self` and resolves to a free verb that only an import
/// of the parent module supplies names that verb, even when a role declares a
/// method of the same name: imports are not inherited.
///
/// REQ-MOD-0005, REQ-MOD-0004, BUG-0177
#[test]
fn an_inherited_import_rejects_a_free_verb_call_that_shares_a_role_method_name() {
    let root = inherited_role_and_self_verb_project(
        "inherited-self-verb",
        "erg note = make_note(); return say(self: abs note);",
    );
    assert_scope_error(&root, "`say` is imported by module `p`, not by `p::c`");
    fs::remove_dir_all(root).expect("remove inherited-self-verb fixture");
}

/// The same name with a receiver that performs the role: the call resolves to
/// the role method and stays a role dispatch, which needs no import.
///
/// REQ-MOD-0005, REQ-MOD-0004, BUG-0177
#[test]
fn an_inherited_import_keeps_a_role_method_call_next_to_a_free_verb_of_its_name() {
    let root = inherited_role_and_self_verb_project(
        "inherited-role-next-to-verb",
        "erg voice = make_voice(); return say(self: abs voice);",
    );
    assert_eq!(check_build_run(&root), Some(7));
    fs::remove_dir_all(root).expect("remove inherited-role-next-to-verb fixture");
}

/// A package on the std runtime whose module `p` imports `parent_import` in
/// the file `p/h.act` and whose child module `p::c` imports `child_import` and
/// calls `buffer_size` as `call` (the size of a fresh four-byte buffer, 4).
fn std_import_project(name: &str, parent_import: &str, child_import: &str, call: &str) -> PathBuf {
    let root = project(
        name,
        &[
            (
                "main.act",
                "import { p, p::c };\n\"\"\"Entry point: exits with the size of a fresh buffer.\"\"\"\nverb main() -> Int { erg z = p::zero(); return c::size_of_fresh() + z; }\n",
            ),
            (
                "p/p.act",
                "\"\"\"Re-export the h module declarations for the fixture project.\"\"\" open h;\n\"\"\"Re-export the child module declarations for the fixture project.\"\"\" open c;\n",
            ),
            (
                "p/h.act",
                &format!(
                    "{parent_import}\n\"\"\"Returns zero: takes no input and has no effect.\"\"\" open verb zero() -> Int {{ return 0; }}\n"
                ),
            ),
            (
                "p/c/c.act",
                "\"\"\"Re-export the f module declarations for the fixture project.\"\"\" open f;\n",
            ),
            (
                "p/c/f.act",
                &format!(
                    "{child_import}\n\"\"\"Returns the size of a fresh buffer: takes no input and returns the count.\"\"\"\nopen verb size_of_fresh() -> Int {{\n    erg bytes = Buffer[4];\n    erg result = {call}(buffer: abs bytes);\n    return case dat result {{ Result.Ok(n) => n, Result.Err(_) => 1, }};\n}}\n"
                ),
            ),
        ],
    );
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"scope-{name}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\n"
        ),
    )
    .expect("write std runtime manifest");
    let lock = actus(&root, &["lock"]);
    assert!(lock.status.success(), "lock stderr: {}", stderr(&lock));
    root
}

fn assert_not_inherited(root: &Path) {
    assert_scope_error(
        root,
        "`buffer_size` is imported by module `p`, not by `p::c`; imports are not inherited, so add the import to a file of `p::c`: `import { std::io }` and qualify the name with `io::`, or `import { open std::io }`",
    );
    let stderr = stderr(&actus(root, &["check", "--strict", "src/main.act"]));
    assert!(stderr.contains("f.act: error[E1119] at 5:18"), "stderr: {stderr}");
}

/// A plain import of another unit written in the parent module is not
/// inherited by the child module.
///
/// REQ-MOD-0005, BUG-0183
#[test]
fn plain_import_of_another_unit_in_a_parent_is_not_inherited() {
    let root = std_import_project("std-parent-plain", "import std::io;", "", "buffer_size");
    assert_not_inherited(&root);
    fs::remove_dir_all(root).expect("remove std-parent-plain fixture");
}

/// An `open` import of another unit written in the parent module is not
/// inherited either.
///
/// REQ-MOD-0005, BUG-0183
#[test]
fn open_import_of_another_unit_in_a_parent_is_not_inherited() {
    let root = std_import_project("std-parent-open", "import { open std::io };", "", "buffer_size");
    assert_not_inherited(&root);
    fs::remove_dir_all(root).expect("remove std-parent-open fixture");
}

/// The child that imports the unit itself qualifies the spelling, as
/// ADR-0087 prefers, whatever its parent imports.
///
/// REQ-MOD-0005, BUG-0183
#[test]
fn child_with_its_own_import_of_another_unit_qualifies_and_runs() {
    let root = std_import_project(
        "std-child-own",
        "import std::io;",
        "import { std::io };",
        "io::buffer_size",
    );
    assert_eq!(check_build_run(&root), Some(4));
    fs::remove_dir_all(root).expect("remove std-child-own fixture");
}

/// The child that writes an `open` import of the unit sees its names
/// unqualified, as rule 4 of ADR-0110 says.
///
/// REQ-MOD-0005, REQ-MOD-0003, BUG-0183
#[test]
fn child_with_its_own_open_import_of_another_unit_runs_unqualified() {
    let root = std_import_project(
        "std-child-open",
        "import std::io;",
        "import { open std::io };",
        "buffer_size",
    );
    assert_eq!(check_build_run(&root), Some(4));
    fs::remove_dir_all(root).expect("remove std-child-open fixture");
}
