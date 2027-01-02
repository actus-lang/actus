//! The actions on bytes that an object for a target without a C library has itself.

use actus::ast::Role;
use actus::codegen::{
    BackendBlock, BackendBlockId, BackendFunction, BackendInstruction, BackendModule,
    BackendParameter, BackendPassingMode, BackendReturn, BackendReturnMode, BackendValueId,
    BackendValueType, SymbolIdentity, SymbolKind, llvm::emit_object_bytes,
};
use actus::lexer::SourceSpan;
use actus::target::TargetSpec;
use object::{Object, ObjectSymbol};

const SPAN: SourceSpan = SourceSpan { start: 0, end: 1 };

/// A module whose verb copies 5000 bytes between two places, and then writes zero to as many.
fn module(instructions: &[BackendInstruction]) -> BackendModule {
    let parameter = |name: &str| BackendParameter {
        name: name.to_owned(),
        role: Role::Ins,
        ty: BackendValueType::Pointer,
        passing: BackendPassingMode::Direct,
    };
    let ends = BackendInstruction::Return { value: None, span: SPAN };
    let function = BackendFunction {
        symbol: SymbolIdentity::new("test", SymbolKind::Verb, "act").expect("valid symbol"),
        hosted_entry_return: false,
        parameters: vec![parameter("target"), parameter("source")],
        return_value: BackendReturn {
            role: None,
            ty: BackendValueType::Unit,
            passing: BackendReturnMode::Direct,
        },
        entry: BackendBlockId(0),
        blocks: vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: instructions.iter().cloned().chain([ends]).collect(),
        }],
        cleanup: Vec::new(),
    };
    BackendModule { functions: vec![function], ..Default::default() }
}

fn copy(size: u32) -> BackendInstruction {
    let (destination, source) = (BackendValueId(0), BackendValueId(1));
    BackendInstruction::MemoryCopy { destination, source, size, alignment: 1, span: SPAN }
}

fn zero(size: u32) -> BackendInstruction {
    BackendInstruction::StorageZero { address: BackendValueId(0), size, alignment: 1, span: SPAN }
}

fn object_for(target: &str, instructions: &[BackendInstruction]) -> Vec<u8> {
    let target = TargetSpec::parse(target).expect("the target is known");
    emit_object_bytes(&module(instructions), &target).expect("the object is made")
}

/// The actions on bytes that `bytes` defines, and those that it needs from elsewhere.
fn byte_actions(bytes: &[u8]) -> (Vec<String>, Vec<String>) {
    let file = object::File::parse(bytes).expect("the object is read");
    let named = file.symbols().filter_map(|symbol| {
        let name = symbol.name().ok().filter(|name| name.contains("mem"))?;
        // The name of a weak symbol of COFF stands beside the one of its definition.
        let is_plain = !name.contains('.');
        let has_definition = symbol.is_definition() || symbol.is_weak();
        is_plain.then(|| (name.to_owned(), has_definition))
    });
    let (mut defined, mut needed) = (Vec::new(), Vec::new());
    for (name, has_definition) in named {
        if has_definition { &mut defined } else { &mut needed }.push(name);
    }
    defined.sort();
    (defined, needed)
}

/// What an ARM object calls by the name of the ABI, the builtins for ARM hand to the plain one.
/// REQ-CG-0126
#[test]
fn an_object_without_a_c_library_has_the_actions_on_bytes_that_it_calls() {
    for target in ["x86_64-unknown-none", "x86_64-unknown-uefi", "aarch64-unknown-none"] {
        let (defined, needed) = byte_actions(&object_for(target, &[copy(5000), zero(5000)]));
        assert_eq!(defined, ["memmove", "memset"], "{target}");
        assert!(needed.is_empty(), "{target}: {needed:?}");
    }
    let (defined, needed) =
        byte_actions(&object_for("thumbv7em-none-eabihf", &[copy(5000), zero(5000)]));
    assert_eq!(defined, ["memmove", "memset"]);
    assert!(needed.iter().all(|name| name.starts_with("__aeabi_")), "{needed:?}");
}

/// REQ-CG-0126
#[test]
fn an_object_has_no_action_on_bytes_that_it_does_not_call() {
    let (defined, needed) = byte_actions(&object_for("x86_64-unknown-none", &[copy(8), zero(8)]));
    assert!(defined.is_empty() && needed.is_empty(), "{defined:?} {needed:?}");
    let (defined, _) = byte_actions(&object_for("x86_64-unknown-none", &[copy(5000)]));
    assert_eq!(defined, ["memmove"]);
    // The C library of a hosted target has them.
    let (defined, needed) =
        byte_actions(&object_for("x86_64-unknown-linux-gnu", &[copy(5000), zero(5000)]));
    assert!(defined.is_empty(), "{defined:?}");
    assert_eq!(needed.len(), 2, "{needed:?}");
}

/// Every size up to 40 bytes at every place around the source, so that the target begins before,
/// at, inside and behind it, with each alignment of both.
/// REQ-CG-0126
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn the_actions_on_bytes_keep_what_lies_around_them_and_copy_what_overlaps() {
    let driver = r#"
typedef unsigned long size_t;
extern void *memmove(void *, const void *, size_t);
extern void *memset(void *, int, size_t);
static _Alignas(16) unsigned char bytes[160], expected[160], before[160];
static void fill(void) {
    for (size_t i = 0; i < 160; i++) before[i] = bytes[i] = expected[i] = (unsigned char)(i * 7 + 3);
}
static int differs(void) {
    for (size_t i = 0; i < 160; i++) if (bytes[i] != expected[i]) return 1;
    return 0;
}
int main(void) {
    for (size_t size = 0; size <= 40; size++)
        for (size_t from = 48; from < 64; from++)
            for (size_t to = 0; to + size <= 160; to++) {
                fill();
                for (size_t i = 0; i < size; i++) expected[to + i] = before[from + i];
                if (memmove(bytes + to, bytes + from, size) != bytes + to || differs()) return 1;
            }
    for (size_t size = 0; size <= 40; size++)
        for (size_t to = 0; to < 32; to++) {
            fill();
            for (size_t i = 0; i < size; i++) expected[to + i] = 0xa5;
            if (memset(bytes + to, 0x1a5, size) != bytes + to || differs()) return 2;
        }
    return 0;
}
"#;
    let root = std::env::temp_dir().join(format!("actus-byte-actions-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("the folder is made");
    let object = root.join("bytes.o");
    let bytes = object_for("x86_64-unknown-none", &[copy(5000), zero(5000)]);
    std::fs::write(&object, bytes).expect("the object is written");
    std::fs::write(root.join("driver.c"), driver).expect("the driver is written");
    let built = std::process::Command::new("cc")
        .args(["-fno-builtin", "-O1", "-no-pie", "-o"])
        .arg(root.join("driver"))
        .args([root.join("driver.c"), object])
        .output()
        .expect("the C compiler starts");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let ran = std::process::Command::new(root.join("driver")).status().expect("the driver runs");
    std::fs::remove_dir_all(&root).expect("the folder is removed");
    assert_eq!(ran.code(), Some(0), "1 is a wrong copy, 2 a wrong fill");
}
