use super::result_slot::llvm_ir_for;
use super::*;
use actus::ast::{TopLevelDecl, VerbInstance, decode_type_key};
use actus::lexer::SourceSpan;

/// A struct of 60 008 bytes, which a frame can hold, the declarations of
/// `std::boxed`, and a verb that builds the struct in a block.
const BOXED_PAGE: &str = r#"
enum BoxedError { AllocationFailure, }
struct Page { bytes: Array[u8, 60000], count: Int, inner: Inner, }
struct Inner { n: Int, }
meta effect("allocation")
meta intrinsic("box")
verb box(dat value: Page) -> Result[Boxed[Page], BoxedError];
meta effect("allocation")
verb make(erg count: Int) -> Result[Boxed[Page], BoxedError] {
    return box(value: dat Page { bytes: Array[u8, 60000](), count: count, inner: Inner { n: 2, }, });
}
verb fill(ins page: Page) { page.bytes[59999] = 7; }
meta effect("allocation")
verb main() -> Int {
    erg made = make(count: 4);
    return case dat made { Result.Ok(page) => page.count, Result.Err(_) => 1, };
}
"#;

const HOST: &str = "x86_64-unknown-linux-gnu";

/// The LLVM IR of [`BOXED_PAGE`] for `target`; its verb `box` is imported, as the instance of
/// `std::boxed::box` for `Page` that the specialization makes.
fn boxed_page_ir(target: &str) -> String {
    let (tokens, errors) = scan(BOXED_PAGE);
    assert!(errors.is_empty(), "boxed fixture should lex: {errors:?}");
    let mut program = parse(tokens).expect("boxed fixture should parse");
    let declared = |key| decode_type_key(key, SourceSpan::new(0, 0)).expect("a key of a type");
    let page = declared("T-D12:<standalone>6:<root>4:Page4:PageA0:");
    let boxing = declared("T-D3:std10:std::boxed3:box3:boxA0:").resolved;
    for declaration in &mut program.declarations {
        if let TopLevelDecl::ExternalVerb(verb) = declaration {
            verb.module_import = true;
            verb.identity = boxing;
            verb.instance = Some(VerbInstance {
                type_arguments: vec![page.clone()],
                void_values: Default::default(),
            });
        }
    }
    llvm_ir_for(target, &program, "main")
}

/// The lines of the function `name` in `ir`.
fn function<'a>(ir: &'a str, name: &str) -> Vec<&'a str> {
    let start = ir.find(&format!("@{name}(")).unwrap_or_else(|| panic!("no {name} in {ir}"));
    let start = ir[..start].rfind("define ").expect("a definition");
    ir[start..].lines().take_while(|line| *line != "}").collect()
}

/// The verb that builds a value in a block has no frame slot but the two
/// words of its result, not even for a value that a frame can hold, and copies
/// no more memory than those two words: it asks for the block and stores the
/// parts into it.
///
/// REQ-STD-0019
#[test]
fn the_contents_of_a_box_have_no_frame_slot() {
    let ir = boxed_page_ir(HOST);
    let make = function(&ir, "actus_root__verb_make");
    assert!(make.iter().any(|line| line.contains("call void @actus_boxed_allocate(")), "{ir}");
    for line in &make {
        let word_slot = line.contains("alloca [2 x i64]");
        assert!(!line.contains(" = alloca ") || word_slot, "a slot for the contents: {line}\n{ir}");
        let result = line.contains("i64 16,");
        assert!(!line.contains("llvm.mem") || result, "a copy of the contents: {line}\n{ir}");
        assert!(!line.contains("actus_aggregate_allocate"), "a hidden block: {line}\n{ir}");
    }
    let stores = make.iter().filter(|line| line.trim_start().starts_with("store i32")).count();
    assert!(stores >= 2, "the two parts are stored: {ir}");
}

/// A box is one pointer, passed and returned as a value.
///
/// REQ-STD-0018
#[test]
fn a_box_is_released_through_its_pointer() {
    let ir = boxed_page_ir(HOST);
    assert!(ir.contains("declare void @actus_boxed_allocate(ptr align 8, i64, i64)"), "{ir}");
    let drops = "call void @actus_boxed_drop(ptr";
    assert!(function(&ir, "main").iter().any(|line| line.contains(drops)), "{ir}");
}

/// The runtime writes the answer of `box` where a pointer of the target puts
/// it: the block is the second word of the result, 4 bytes on a target of 32
/// bits and 8 on one of 64.
///
/// REQ-STD-0018, REQ-CG-0022, REQ-FFI-0001
#[test]
fn the_block_of_a_box_is_read_where_the_target_writes_it() {
    for (target, word) in [("thumbv7em-none-eabihf", 4), (HOST, 8)] {
        let ir = boxed_page_ir(target);
        let allocate = format!("@actus_boxed_allocate(ptr align {word}, i64, i64)");
        assert!(ir.contains(&allocate), "{target}: {ir}");
        let make = function(&ir, "actus_root__verb_make").join("\n");
        let load = make.lines().find(|line| line.contains("load ptr, ptr")).unwrap_or_default();
        let field = format!("getelementptr i8, ptr %slot4, i64 {word}\n");
        assert!(
            load.ends_with(&format!("align {word}")) && make.contains(&field),
            "{target}: {ir}"
        );
    }
}
