#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::process::Command;
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
#[cfg(unix)]
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(unix)]
#[test]
fn test_discovers_meta_test_verbs_and_reports_native_results() {
    let root = create_test_project(
        "runner",
        "smoke.act",
        "meta test\nverb smoke() -> Int { return 0; }\n",
    );
    let output = run_command(&root, &["test", "--strict"]);
    assert!(output.status.success(), "test command failed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("1 passed; 0 failed"));
    assert!(stdout.contains("exit code 0"));
    assert!(!stdout.contains("\x1b[32m"));
    assert!(!stdout.contains("\x1b[31m"));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_runner_preserves_effect_and_capability_contracts_on_generated_main() {
    let root = create_test_project(
        "runner-contracts",
        "contracts.act",
        "\"\"\"\ncontract:\npurpose:\n    Return 0 while declaring blocking filesystem effects and the exclusive-create capability, standing in for a primitive that needs them.\noutputs:\n    0.\nside_effects:\n    Declared as a blocking filesystem effect that requires the filesystem.create_exclusive capability; the body performs none.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") meta capability(\"filesystem.create_exclusive\") verb primitive() -> Int { return 0; } meta effect(\"filesystem\", \"blocking\") meta capability(\"filesystem.create_exclusive\") meta test verb contract_test() -> Int { primitive(); return 0; }\n",
    );
    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_isolates_child_output_from_deterministic_runner_report() {
    let root = create_test_project(
        "runner-output",
        "noisy.act",
        "meta test\nverb noisy() -> Int { println(int: 0); return 0; }\n",
    );
    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert_eq!(stdout.lines().filter(|line| *line == "0").count(), 0, "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn lock_command_synchronizes_and_validates_dependency_state() {
    let root = create_test_project(
        "lock-command",
        "smoke.act",
        "meta test\nverb smoke() -> Int { return 0; }\n",
    );
    let update = run_in_project(&root, &["lock"]);
    assert!(update.success());
    let check = run_in_project(&root, &["lock", "--check"]);
    assert!(check.success());
    fs::write(root.join("Actus.lock"), "lockfile_version = 1\n").expect("corrupt lockfile");
    let stale = run_in_project(&root, &["lock", "--check"]);
    assert!(!stale.success());
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_reports_target_filtered_counts_deterministically() {
    let root = create_test_project(
        "runner-targets",
        "targets.act",
        "meta target(\"unix\") meta test\nverb unix_smoke() -> Int { return 0; }\nmeta target(\"windows\") meta test\nverb windows_smoke() -> Int { return 0; }\n",
    );
    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected_name = if cfg!(windows) { "windows_smoke" } else { "unix_smoke" };
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("running 1 test (1 filtered)"), "stdout: {stdout}");
    assert!(stdout.contains(expected_name), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_filters_by_name_module_and_file_without_running_other_tests() {
    let root = create_test_project(
        "runner-filters",
        "unit.act",
        "meta test\nverb selected_unit() -> Int { return 0; }\nmeta test\nverb skipped_unit() -> Int { return 7; }\n",
    );
    fs::create_dir_all(root.join("src/domain/tests")).expect("create module tests directory");
    fs::write(
        root.join("src/domain/tests/other.act"),
        "meta test\nverb selected_domain() -> Int { return private_value(); }\n",
    )
    .expect("write module test file");
    fs::write(root.join("src/domain/domain.act"), "open other;\n").expect("write source facade");
    fs::write(root.join("src/domain/other.act"), "\"\"\"Private verb that returns the constant 0; the test checks that it is not visible outside its module.\"\"\"\nverb private_value() -> Int { return 0; }\n")
        .expect("write source module file");

    let output = run_command(
        &root,
        &["test", "selected", "--module", "domain", "--file", "domain/tests/other.act"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    assert!(stdout.contains("selected_domain"), "stdout: {stdout}");
    assert!(!stdout.contains("selected_unit"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_lists_filtered_canonical_test_names_without_execution() {
    let root = create_test_project(
        "runner-list",
        "list.act",
        "meta test\nverb listed() -> Int { return 7; }\n",
    );
    let output = run_command(&root, &["test", "--list"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("tests::listed"), "stdout: {stdout}");
    assert!(!stdout.contains("passed"), "list mode must not execute tests: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_parallel_execution_reports_each_completed_test() {
    let root = create_test_project(
        "runner-parallel-order",
        "order.act",
        "meta test\nverb zeta() -> Int { return 0; }\nmeta test\nverb alpha() -> Int { return 0; }\n",
    );
    let output = run_command(&root, &["test", "--test-threads", "2"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("test tests::alpha"), "alpha result missing: {stdout}");
    assert!(stdout.contains("test tests::zeta"), "zeta result missing: {stdout}");
    assert!(!stdout.contains("[001/002]"), "index should not be displayed: {stdout}");
    assert!(stdout.contains("2 passed; 0 failed; finished in "), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_rejects_project_tests_in_subdirectories_without_a_module_to_move_to() {
    let root = create_test_project(
        "runner-subdirectory",
        "unmapped.act",
        "meta test\nverb unmapped() -> Int { return 0; }\n",
    );
    fs::create_dir_all(root.join("tests/unmapped")).expect("create nested test directory");
    fs::rename(root.join("tests/unmapped.act"), root.join("tests/unmapped/case.act"))
        .expect("move test into nested directory");
    let output = run_command(&root, &["test"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "nested project test unexpectedly passed");
    assert!(stderr.contains("E1143"), "stderr: {stderr}");
    assert!(stderr.contains("tests/unmapped/case.act"), "stderr: {stderr}");
    assert!(stderr.contains("no module mirrors it"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn fixture_resolves_nested_sibling_aliases_and_qualified_types() {
    let root = create_test_project(
        "runner-mirrored-qualified-consumer",
        "placeholder.act",
        "meta test\nverb unused() -> Int { return 0; }\n",
    );
    fs::remove_file(root.join("tests/placeholder.act")).expect("remove placeholder test");
    fs::create_dir_all(root.join("src/parent/left/contract"))
        .expect("create left contract directory");
    fs::create_dir_all(root.join("src/parent/right/contract"))
        .expect("create right contract directory");

    fs::write(root.join("src/parent/parent.act"), "\"\"\"Re-export the left module declarations for the fixture project.\"\"\" open left; \"\"\"Re-export the right module declarations for the fixture project.\"\"\" open right;\n")
        .expect("write parent facade");
    fs::write(root.join("src/parent/left/left.act"), "\"\"\"Re-export the contract module declarations for the fixture project.\"\"\" open contract;\n")
        .expect("write left facade");
    fs::write(root.join("src/parent/right/right.act"), "\"\"\"Re-export the contract module declarations for the fixture project.\"\"\" open contract;\n")
        .expect("write right facade");
    fs::write(
        root.join("src/parent/left/contract/contract.act"),
        "\"\"\"Re-export the api module declarations for the fixture project.\"\"\" open api;\n",
    )
    .expect("write left contract facade");
    fs::write(
        root.join("src/parent/left/contract/api.act"),
        "\"\"\"Return the fixed Int value that the left value fixture check expects.\"\"\" open verb left_value() -> Int { return 20; }\n",
    )
    .expect("write left contract");
    fs::write(
        root.join("src/parent/right/contract/contract.act"),
        "\"\"\"Re-export the api module declarations for the fixture project.\"\"\" open api;\n",
    )
    .expect("write right contract facade");
    fs::write(
        root.join("src/parent/right/contract/api.act"),
        "\"\"\"Return the fixed Int value that the right value fixture check expects.\"\"\" open verb right_value() -> Int { return 22; }\n",
    )
    .expect("write right contract");
    fs::create_dir_all(root.join("src/types")).expect("create qualified type module");
    fs::write(root.join("src/types/types.act"), "\"\"\"Re-export the envelope module declarations for the fixture project.\"\"\" open envelope;\n")
        .expect("write qualified type facade");
    fs::write(root.join("src/types/envelope.act"), "\"\"\"A fixture struct that holds one integer value.\"\"\" open struct Envelope { \"\"\"The integer value held by the envelope.\"\"\" value: Int, }\n")
        .expect("write qualified type");
    fs::write(
        root.join("tests/qualified_consumer.act"),
        "import { types, parent::left::contract as left_contract, parent::right::contract as right_contract };\n\"\"\"Builds an Envelope from the types module with value 0 and returns its value plus the left and right values obtained through two contract module aliases.\"\"\"\nverb combine() -> Int { erg envelope: types::Envelope = types::Envelope { value: 0, }; return envelope.value + left_contract::left_value() + right_contract::right_value(); }\nmeta test\nverb nested_sibling_aliases() -> Int { return combine() - 42; }\n",
    )
    .expect("write qualified consumer test");

    let output = run_command(&root, &["test", "--strict"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "stdout: {stdout}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("tests::nested_sibling_aliases ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn module_test_preserves_descendant_canonical_imports() {
    let root = create_test_project(
        "runner-module-descendant-imports",
        "placeholder.act",
        "meta test\nverb unused() -> Int { return 0; }\n",
    );
    fs::remove_file(root.join("tests/placeholder.act")).expect("remove placeholder test");
    fs::create_dir_all(root.join("src/parent/tests")).expect("create module tests directory");
    fs::create_dir_all(root.join("src/parent/left/contract"))
        .expect("create left contract directory");
    fs::create_dir_all(root.join("src/parent/right/contract"))
        .expect("create right contract directory");
    fs::create_dir_all(root.join("src/types")).expect("create qualified type module");

    fs::write(root.join("src/parent/parent.act"), "\"\"\"Re-export the left module declarations for the fixture project.\"\"\" open left; \"\"\"Re-export the right module declarations for the fixture project.\"\"\" open right;\n")
        .expect("write parent facade");
    fs::write(root.join("src/parent/left/left.act"), "\"\"\"Re-export the contract module declarations for the fixture project.\"\"\" open contract;\n")
        .expect("write left facade");
    fs::write(root.join("src/parent/right/right.act"), "\"\"\"Re-export the contract module declarations for the fixture project.\"\"\" open contract;\n")
        .expect("write right facade");
    fs::write(
        root.join("src/parent/left/contract/contract.act"),
        "\"\"\"Re-export the api module declarations for the fixture project.\"\"\" open api;\n",
    )
    .expect("write left contract facade");
    fs::write(
        root.join("src/parent/left/contract/api.act"),
        "\"\"\"Return the fixed Int value that the left value fixture check expects.\"\"\" open verb left_value() -> Int { return 20; }\n",
    )
    .expect("write left contract");
    fs::write(
        root.join("src/parent/right/contract/contract.act"),
        "\"\"\"Re-export the api module declarations for the fixture project.\"\"\" open api;\n",
    )
    .expect("write right contract facade");
    fs::write(
        root.join("src/parent/right/contract/api.act"),
        "\"\"\"Return the fixed Int value that the right value fixture check expects.\"\"\" open verb right_value() -> Int { return 22; }\n",
    )
    .expect("write right contract");
    fs::write(root.join("src/types/types.act"), "\"\"\"Re-export the envelope module declarations for the fixture project.\"\"\" open envelope;\n")
        .expect("write qualified type facade");
    fs::write(root.join("src/types/envelope.act"), "\"\"\"A fixture struct that holds one integer value.\"\"\" open struct Envelope { \"\"\"The integer value held by the envelope.\"\"\" value: Int, }\n")
        .expect("write qualified type");
    fs::write(
        root.join("src/parent/consumer.act"),
        "import { types, parent::left::contract as left_contract, parent::right::contract as right_contract };\n\"\"\"Builds an Envelope from the types module with value 0 and returns its value plus the left and right values obtained through two contract module aliases.\"\"\"\nverb combine() -> Int { erg envelope: types::Envelope = types::Envelope { value: 0, }; return envelope.value + left_contract::left_value() + right_contract::right_value(); }\n",
    )
    .expect("write consumer source");
    fs::write(
        root.join("src/parent/tests/consumer.act"),
        "meta test\nverb nested_sibling_aliases() -> Int { return combine() - 42; }\n",
    )
    .expect("write module test");

    let output = run_command(&root, &["test", "--strict"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "stdout: {stdout}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("parent::nested_sibling_aliases ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_links_imported_module_objects_for_meta_tests() {
    let root = create_test_project(
        "runner-module",
        "module.act",
        "import { open math }; meta test\nverb smoke() -> Int { return add(); }\n",
    );
    fs::create_dir_all(root.join("src/math")).expect("create module directory");
    fs::write(root.join("src/math/math.act"), "open api;\n").expect("write module facade");
    fs::write(root.join("src/math/api.act"), "open verb add() -> Int { return 0; }\n")
        .expect("write module implementation");

    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("smoke ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_treats_configuration_as_a_package_module() {
    let root = create_test_project(
        "runner-config",
        "config_test.act",
        "import { open config }; meta test\nverb reads_config() -> Int { return LIMIT as Int - 30; }\n",
    );
    fs::create_dir_all(root.join("src/config")).expect("create config directory");
    fs::write(root.join("src/config/config.act"), "open values;\n").expect("write config facade");
    fs::write(root.join("src/config/values.act"), "open const LIMIT: u8 = 30u8;\n")
        .expect("write config values");

    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("reads_config ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_compiles_meta_tests_against_their_complete_sibling_module() {
    let root = create_test_project(
        "runner-sibling-module",
        "placeholder.act",
        "meta test\nverb unused() -> Int { return 0; }\n",
    );
    fs::remove_file(root.join("tests/placeholder.act")).expect("remove placeholder test");
    fs::create_dir_all(root.join("src/aie/tests")).expect("create module directory");
    fs::write(root.join("src/aie/aie.act"), "open fabric; open engine;\n")
        .expect("write module facade");
    fs::write(root.join("src/aie/fabric.act"), "open struct CorticalFabric { marker: Int, }\n")
        .expect("write sibling type");
    fs::write(root.join("src/aie/engine.act"), "open verb tick() -> Int { return 0; }\n")
        .expect("write sibling verb");
    fs::write(
        root.join("src/aie/tests/engine.act"),
        "meta test\nverb sees_sibling_type() -> Int {\n    erg fabric: CorticalFabric = CorticalFabric { marker: 0 };\n    return fabric.marker;\n}\n",
    )
    .expect("write module test");

    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("aie::sees_sibling_type ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn project_test_cannot_call_a_private_verb_through_an_open_import() {
    let root = create_test_project(
        "runner-friend-scope-open",
        "internal.act",
        "import { open math }; meta test\nverb calls_private_helper() -> Int { return private_value() - 42; }\n",
    );
    fs::create_dir_all(root.join("src/math")).expect("create module directory");
    fs::write(root.join("src/math/math.act"), "open api;\n").expect("write module facade");
    fs::write(root.join("src/math/api.act"), "\"\"\"Private verb that returns the constant 42.\"\"\"\nverb private_value() -> Int { return 42; }\n")
        .expect("write private implementation");

    let output = run_test_command(&root);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "a project test reached a private verb");
    assert!(stderr.contains("E1109"), "stderr: {stderr}");
    assert!(stderr.contains("private_value"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn project_test_cannot_call_a_private_verb_through_a_grouped_qualified_import() {
    let root = create_test_project(
        "runner-friend-scope-grouped",
        "internal.act",
        "import { open math }; meta test\nverb calls_private_helper() -> Int { return math::private_value() - 42; }\n",
    );
    fs::create_dir_all(root.join("src/math")).expect("create module directory");
    fs::write(root.join("src/math/math.act"), "open api;\n").expect("write module facade");
    fs::write(root.join("src/math/api.act"), "\"\"\"Private verb that returns the constant 42.\"\"\"\nverb private_value() -> Int { return 42; }\n")
        .expect("write private implementation");

    let output = run_test_command(&root);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "a project test reached a private verb");
    assert!(stderr.contains("E1109"), "stderr: {stderr}");
    assert!(stderr.contains("private_value"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn project_test_cannot_call_a_private_verb_through_a_qualified_import() {
    let root = create_test_project(
        "runner-friend-scope-qualified",
        "internal.act",
        "import math; meta test\nverb calls_private_helper() -> Int { return math::private_value() - 42; }\n",
    );
    fs::create_dir_all(root.join("src/math")).expect("create module directory");
    fs::write(root.join("src/math/math.act"), "open api;\n").expect("write module facade");
    fs::write(root.join("src/math/api.act"), "\"\"\"Private verb that returns the constant 42.\"\"\"\nverb private_value() -> Int { return 42; }\n")
        .expect("write private implementation");

    let output = run_test_command(&root);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "a project test reached a private verb");
    assert!(stderr.contains("E1109"), "stderr: {stderr}");
    assert!(stderr.contains("private_value"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_discovers_meta_tests_inside_a_child_facade_tree() {
    let root = create_test_project(
        "runner-child-module",
        "placeholder.act",
        "meta test\nverb unused() -> Int { return 0; }\n",
    );
    fs::remove_file(root.join("tests/placeholder.act")).expect("remove placeholder test");
    let child = root.join("src/device/runtime");
    fs::create_dir_all(child.join("tests")).expect("create nested module directory");
    fs::write(root.join("src/device/device.act"), "open runtime;\n").expect("write parent facade");
    fs::write(child.join("runtime.act"), "open engine;\n").expect("write child facade");
    fs::write(child.join("engine.act"), "open verb runtime_value() -> Int { return 42; }\n")
        .expect("write child sibling");
    fs::write(
        child.join("tests/scope.act"),
        "meta test\nverb sees_parent_scope() -> Int { return runtime_value() - 42; }\n",
    )
    .expect("write child module test");

    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("device::runtime::sees_parent_scope ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_native_runner_keeps_transitive_sibling_facade_dependencies() {
    let root = create_test_project(
        "runner-transitive-sibling-facade",
        "transitive.act",
        "import { open aie }; meta test\nverb smoke() -> Int { return allocate_column_index() as Int - 1; }\n",
    );
    fs::create_dir_all(root.join("src/aie/runtime")).expect("create runtime directory");
    fs::write(root.join("src/aie/aie.act"), "open runtime; open resident;\n")
        .expect("write parent facade");
    fs::write(root.join("src/aie/runtime/runtime.act"), "open api;\n")
        .expect("write runtime facade");
    fs::write(
        root.join("src/aie/runtime/api.act"),
        "open verb allocate_column_index() -> u32 { return 1u32; }\n",
    )
    .expect("write runtime implementation");
    fs::write(
        root.join("src/aie/resident.act"),
        "open runtime; open verb resident_step() -> u32 { return allocate_column_index(); }\n",
    )
    .expect("write sibling facade implementation");

    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("smoke ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn file_limitless_metadata_does_not_change_nested_native_dependency_roots() {
    let root = create_test_project(
        "runner-limitless-roots",
        "nested.act",
        "meta limitless(\"file\")\nimport { open aie };\nmeta test\nverb forwards_through_nested_facade() -> Int { return step() - 42; }\n",
    );
    let forwarding = root.join("src/aie/runtime");
    fs::create_dir_all(&forwarding).expect("create nested runtime directory");
    fs::write(root.join("src/aie/aie.act"), "open runtime;\n").expect("write root facade");
    fs::write(forwarding.join("runtime.act"), "open forwarding;\n").expect("write child facade");
    fs::write(
        forwarding.join("forwarding.act"),
        "meta limitless(\"file\")\nopen verb step() -> Int { return private_step(); }\n\"\"\"Private verb that returns the result of leaf_step.\"\"\"\nverb private_step() -> Int { return leaf_step(); }\n\"\"\"Private verb that returns the constant 42; it is the leaf of a private call chain.\"\"\"\nverb leaf_step() -> Int { return 42; }\n",
    )
    .expect("write nested forwarding implementation");

    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("forwards_through_nested_facade ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_specializes_nested_generic_facade_dependencies() {
    let root = create_test_project(
        "runner-generic-closure",
        "nested_generic.act",
        "import { open aie };\nmeta test\nverb nested_generic() -> Int {\n    erg storage: Storage[4] = Storage[4] { values: Array[u32, 4]() };\n    return outer(storage: ins storage) as Int - 4;\n}\n",
    );
    let api = root.join("src/aie/runtime");
    fs::create_dir_all(&api).expect("create nested generic module");
    fs::write(root.join("src/aie/aie.act"), "open runtime;\n").expect("write root facade");
    fs::write(api.join("runtime.act"), "open api;\n").expect("write child facade");
    fs::write(
        api.join("api.act"),
        "open struct Storage[N: Usize] { erg values: Array[u32, N], }\n\"\"\"Returns the generic capacity argument N, as a u32, of an exclusively borrowed Storage.\"\"\"\nverb inner[N: Usize](ins storage: Storage[N]) -> u32 { return N as u32; }\nopen verb outer[N: Usize](ins storage: Storage[N]) -> u32 { return inner(storage: ins storage); }\n",
    )
    .expect("write generic implementation");

    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "stdout: {stdout}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("nested_generic ... ok"), "stdout: {stdout}");
    assert!(stdout.contains("1 passed; 0 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn test_propagates_non_zero_meta_test_exit_status() {
    let root = create_test_project(
        "runner-failure",
        "failure.act",
        "meta test\nverb fails() -> Int { return 7; }\n",
    );
    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout.contains("FAILED ("), "stdout: {stdout}");
    assert!(stdout.contains("exit code 7"), "stdout: {stdout}");
    assert!(stdout.contains("0 passed; 1 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn fmt_check_reports_drift_then_accepts_canonical_output() {
    let root = std::env::temp_dir().join(format!("actus-fmt-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"formatter\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "\"\"\"Entry point written without whitespace that returns 0.\"\"\"\nverb main()->Int{return 0;}\n").expect("write source");
    let before = run_in_project(&root, &["fmt", "--check"]);
    assert!(!before.success());
    assert!(run_in_project(&root, &["fmt"]).success());
    assert!(run_in_project(&root, &["fmt", "--check"]).success());
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn fmt_is_idempotent_across_nested_facade_sources() {
    let root = std::env::temp_dir().join(format!("actus-fmt-nested-{}", unique_suffix()));
    let child = root.join("src/device/runtime");
    fs::create_dir_all(&child).expect("create nested source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"fmt-nested\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/device/device.act"), "open runtime;\n").expect("write parent facade");
    fs::write(child.join("runtime.act"), "open api;\n").expect("write child facade");
    fs::write(child.join("api.act"), "\"\"\"Entry point written without whitespace that returns 42.\"\"\"\nverb main()->Int{return 42;}\n")
        .expect("write child implementation");

    assert!(!run_in_project(&root, &["fmt", "--check"]).success());
    assert!(run_in_project(&root, &["fmt"]).success());
    assert!(run_in_project(&root, &["fmt", "--check"]).success());
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
fn create_test_project(name: &str, file: &str, source: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("actus-{name}-{}", unique_suffix()));
    fs::create_dir_all(root.join("tests")).expect("create test directory");
    fs::write(
        root.join("Actus.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n"),
    )
    .expect("write manifest");
    fs::write(root.join("tests").join(file), source).expect("write test source");
    root
}

#[cfg(unix)]
fn run_test_command(root: &std::path::Path) -> std::process::Output {
    run_command(root, &["test"])
}

#[cfg(unix)]
fn run_in_project(root: &std::path::Path, arguments: &[&str]) -> std::process::ExitStatus {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .status()
        .expect("run project command")
}

#[cfg(unix)]
fn run_command(root: &std::path::Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run project command")
}

#[cfg(unix)]
#[test]
fn test_reports_a_failed_runtime_check_with_its_location() {
    let root = create_test_project(
        "runner-check",
        "overflow.act",
        "meta test\nverb overflows() -> Int {\n    erg x: u8 = 250u8;\n    erg y: u8 = x + 10u8;\n    return y as Int;\n}\n",
    );
    let output = run_test_command(&root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "stdout: {stdout}");
    assert!(stdout.contains("exit code 101"), "stdout: {stdout}");
    assert!(
        stdout.contains("error: integer overflow at tests/overflow.act:4:17"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("0 passed; 1 failed"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(root);
}
