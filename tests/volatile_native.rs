use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use object::{Object, ObjectSymbol};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn compiler() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_actus"))
}

#[cfg(all(feature = "llvm", feature = "cranelift"))]
const NATIVE_BACKENDS: &[&str] = &["llvm", "cranelift"];
#[cfg(all(feature = "llvm", not(feature = "cranelift")))]
const NATIVE_BACKENDS: &[&str] = &["llvm"];
#[cfg(all(feature = "cranelift", not(feature = "llvm")))]
const NATIVE_BACKENDS: &[&str] = &["cranelift"];
#[cfg(not(any(feature = "llvm", feature = "cranelift")))]
const NATIVE_BACKENDS: &[&str] = &[];

fn undefined_symbols(output: &PathBuf) -> Vec<String> {
    let bytes = fs::read(output).expect("read generated object");
    let object = object::File::parse(bytes.as_slice()).expect("parse generated object");
    object
        .symbols()
        .filter(|symbol| symbol.is_undefined())
        .filter_map(|symbol| symbol.name().ok().map(str::to_owned))
        .collect()
}

fn is_provider_symbol(symbol: &str) -> bool {
    symbol.trim_start_matches('_') == "provider"
}

#[test]
fn typed_volatile_read_fixture_emits_checked_native_call() {
    let root = std::env::temp_dir().join(format!("actus-volatile-read-{}", unique_suffix()));
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("create fixture source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"volatile_read_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("write fixture manifest");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        r#"
import { open std::volatile };

meta repr(C)
meta volatile
struct Registers {
    status: u32,
    data: u32,
}

"""
contract:
purpose:
    Declare the foreign C symbol provider, which returns the address of a register block that can be read with volatile loads.
outputs:
    A VolatileAddress of Registers.
ownership:
    The address is a read-only capability value.
abi:
    unsafe extern C symbol provider with no parameters.
"""
unsafe extern "C" verb provider() -> VolatileAddress[Registers];

"""
contract:
purpose:
    Read a u32 register at offset 4 through a volatile load and return it as Int, or -1 on failure.
outputs:
    The register value as Int, or -1 when the read fails.
ownership:
    The address is borrowed by the volatile read.
errors:
    A volatile read error maps to -1.
side_effects:
    Performs a volatile read of device memory.
"""
meta effect("volatile")
verb main() -> Int {
    erg address = provider();
    erg result = volatile_read_u32[Registers, 4](address: abs address);
    return case dat result {
        Result.Ok(value) => value as Int,
        Result.Err(_) => -1,
    };
}
"#,
    )
    .expect("write fixture source");

    for backend in NATIVE_BACKENDS {
        let output = root.join(format!("volatile-read-{backend}.o"));
        let build = Command::new(compiler())
            .current_dir(&root)
            .args(["build", "--strict", "--backend", backend, "--emit", "obj", "-o"])
            .arg(&output)
            .output()
            .expect("start Actus object build");
        assert!(
            build.status.success(),
            "{backend} backend failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );

        let undefined = undefined_symbols(&output);
        assert!(
            undefined
                .iter()
                .any(|symbol| symbol.trim_start_matches('_') == "actus_volatile_read_u32"),
            "checked volatile read call missing for {backend}: {undefined:?}"
        );
        assert!(
            undefined.iter().any(|symbol| is_provider_symbol(symbol)),
            "trusted provider symbol missing for {backend}: {undefined:?}"
        );
    }
    fs::remove_dir_all(root).expect("remove volatile read fixture");
}

#[test]
fn typed_volatile_write_fixture_requires_capability_and_emits_checked_native_call() {
    let root = std::env::temp_dir().join(format!("actus-volatile-write-{}", unique_suffix()));
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("create fixture source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"volatile_write_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("write fixture manifest");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        r#"
import { open std::volatile };

meta repr(C)
meta volatile
struct Registers {
    status: u32,
    data: u32,
}

"""
contract:
purpose:
    Declare the foreign C symbol provider, which returns the address of a register block that can be written with volatile stores.
outputs:
    A VolatileWriteAddress of Registers.
ownership:
    The address is a write capability value.
abi:
    unsafe extern C symbol provider with no parameters.
"""
unsafe extern "C" verb provider() -> VolatileWriteAddress[Registers];

"""
contract:
purpose:
    Write the u32 value 7 to a register at offset 4 through a volatile store and report success.
outputs:
    0 when the write succeeds, 1 when it fails.
ownership:
    The address is an exclusive ins loan used by the volatile write.
errors:
    A volatile write error maps to 1.
side_effects:
    Performs a volatile write to device memory; requires the volatile.write capability.
"""
meta effect("volatile")
meta capability("volatile.write")
verb main() -> Int {
    erg address = provider();
    erg write_value: u32 = 7u32;
    erg result = volatile_write_u32[Registers, 4](address: ins address, value: erg write_value);
    return case dat result {
        Result.Ok() => 0,
        Result.Err(_) => 1,
    };
}
"#,
    )
    .expect("write fixture source");

    for backend in NATIVE_BACKENDS {
        let output = root.join(format!("volatile-write-{backend}.o"));
        let build = Command::new(compiler())
            .current_dir(&root)
            .args(["build", "--strict", "--backend", backend, "--emit", "obj", "-o"])
            .arg(&output)
            .output()
            .expect("start Actus object build");
        assert!(
            build.status.success(),
            "{backend} backend failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );

        let undefined = undefined_symbols(&output);
        assert!(
            undefined
                .iter()
                .any(|symbol| symbol.trim_start_matches('_') == "actus_volatile_write_u32"),
            "checked volatile write call missing for {backend}: {undefined:?}"
        );
        assert!(
            undefined.iter().any(|symbol| is_provider_symbol(symbol)),
            "trusted provider symbol missing for {backend}: {undefined:?}"
        );
    }
    fs::remove_dir_all(root).expect("remove volatile write fixture");
}

/// GitHub issue #359: the first field of a register block is at offset 0. The program reads it,
/// writes it and reads it again, and the field after it keeps its value.
/// REQ-TYPE-0082
#[cfg(target_os = "linux")]
#[test]
fn the_first_field_of_a_register_block_is_read_and_written_at_offset_0() {
    let source = r#"
import { open std::volatile };

meta repr(C)
meta volatile
struct Registers {
    status: u32,
    data: u32,
}

unsafe extern "C" verb readable_registers() -> VolatileAddress[Registers];
unsafe extern "C" verb writable_registers() -> VolatileWriteAddress[Registers];

meta effect("volatile")
meta capability("volatile.write")
verb exchange() -> Result[u32, VolatileError] {
    erg readable = readable_registers();
    erg writable = writable_registers();
    erg before = volatile_read_u32[Registers, 0](address: abs readable)?;
    volatile_write_u32[Registers, 0](address: ins writable, value: 5u32)?;
    erg after = volatile_read_u32[Registers, 0](address: abs readable)?;
    erg data = volatile_read_u32[Registers, 4](address: abs readable)?;
    return Ok(before * 100u32 + after * 10u32 + data);
}

meta effect("volatile")
meta capability("volatile.write")
verb main() -> Int {
    erg exchanged = exchange();
    return case dat exchanged {
        Result.Ok(seen) => if seen == 790u32 { 42 } else { 1 },
        Result.Err(_) => 2,
    };
}
"#;
    for backend in NATIVE_BACKENDS {
        assert_eq!(run_with_registers(source, backend), Some(42), "{backend}");
    }
}

/// GitHub issue #398: a verb that is lent an address of device memory gives it another one. The
/// store after the call reaches the other block, and the first block keeps its value. A C function
/// is handed the address itself.
/// REQ-CG-0086
#[cfg(target_os = "linux")]
#[test]
fn a_lent_address_that_is_replaced_names_the_other_register_block() {
    let source = r#"
import { open std::volatile };

meta repr(C)
meta volatile
struct Registers {
    status: u32,
    data: u32,
}

unsafe extern "C" verb readable_registers() -> VolatileAddress[Registers];
unsafe extern "C" verb writable_registers() -> VolatileWriteAddress[Registers];
unsafe extern "C" verb readable_other_registers() -> VolatileAddress[Registers];
unsafe extern "C" verb writable_other_registers() -> VolatileWriteAddress[Registers];

verb choose(ins at: VolatileWriteAddress[Registers], ins from: VolatileAddress[Registers]) {
    at = writable_other_registers();
    from = readable_other_registers();
}

meta effect("volatile")
meta capability("volatile.write")
verb exchange() -> Result[u32, VolatileError] {
    erg from = readable_registers();
    erg at = writable_registers();
    for erg turn in 0..2 {
        if turn == 1 { choose(at: ins at, from: ins from); }
    }
    volatile_write_u32[Registers, 0](address: ins at, value: 5u32)?;
    erg chosen = volatile_read_u32[Registers, 0](address: abs from)?;
    erg first = readable_registers();
    erg kept = volatile_read_u32[Registers, 0](address: abs first)?;
    return Ok(chosen * 10u32 + kept);
}

meta effect("volatile")
meta capability("volatile.write")
verb main() -> Int {
    erg exchanged = exchange();
    return case dat exchanged {
        Result.Ok(seen) => if seen == 57u32 { 42 } else { 1 },
        Result.Err(_) => 2,
    };
}
"#;
    for backend in NATIVE_BACKENDS {
        assert_eq!(run_with_registers(source, backend), Some(42), "{backend}");
    }
}

/// Runs `source` with the register blocks of `tests/fixtures/ffi/volatile_registers.c`.
#[cfg(target_os = "linux")]
fn run_with_registers(source: &str, backend: &str) -> Option<i32> {
    let root = std::env::temp_dir().join(format!("actus-volatile-run-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create fixture source directory");
    fs::write(root.join("src/main.act"), source).expect("write fixture source");
    let object = root.join("registers.o");
    let fixture = "tests/fixtures/ffi/volatile_registers.c";
    run_tool(Command::new("cc").args(["-c", fixture, "-o"]).arg(&object));
    run_tool(Command::new("ar").arg("crs").arg(root.join("libregisters.a")).arg(object));
    let manifest = root.join("Actus.toml");
    fs::write(
        &manifest,
        format!(
            "[package]\nname = \"volatile_run_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nbackend = \"{backend}\"\nlibrary_paths = [\".\"]\n\n[[build.libraries]]\nname = \"registers\"\nkind = \"static\"\n"
        ),
    )
    .expect("write fixture manifest");
    let _ = actus::configuration::ActusLock::sync(&manifest);
    let executable = root.join("main");
    let mut build = Command::new(compiler());
    build.current_dir(&root).args(["build", "--emit", "exe", "-o"]).arg(&executable);
    run_tool(&mut build);
    let status = Command::new(&executable).status().expect("run the linked fixture");
    fs::remove_dir_all(root).expect("remove volatile run fixture");
    status.code()
}

#[cfg(target_os = "linux")]
fn run_tool(command: &mut Command) {
    let status = command.status().expect("start the native tool");
    assert!(status.success(), "{command:?}");
}
