use std::path::PathBuf;

use actus::lexer::scan;
use actus::modules::{ModuleResolver, analyze_module, analyze_with_imports, exports_module};
use actus::parser::parse;

fn std_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("library/std/src")
}

#[test]
fn region_facade_exports_checked_public_operations() {
    let resolver = ModuleResolver::new(std_root());
    let exports = exports_module(&resolver, "region").expect("std region facade should resolve");
    assert!(exports.contains("verb", "region_open"));
    assert!(exports.contains("verb", "region_read"));
    assert!(exports.contains("verb", "region_read_range"));
    assert!(exports.contains("verb", "region_write"));
    assert!(exports.contains("verb", "region_write_range"));
    assert!(exports.contains("verb", "region_publish"));
    assert!(exports.contains("verb", "region_cancel"));
    assert!(exports.contains("verb", "region_close"));
    assert!(exports.contains("verb", "region_remap"));
    assert!(exports.contains("verb", "region_logical_length"));
    assert!(exports.contains("verb", "region_window_start"));
    assert!(exports.contains("verb", "region_window_count"));
    assert!(exports.contains("verb", "region_generation"));
    assert!(exports.contains("verb", "region_dirty"));
    assert!(exports.contains("verb", "region_pin"));
    assert!(exports.contains("verb", "region_unpin"));
    assert!(exports.contains("verb", "region_pinned"));
    assert!(exports.contains("enum", "RegionError"));
    analyze_module(&resolver, "region").expect("std region declarations should be valid");
}

#[test]
fn region_private_bridges_are_not_exported() {
    let source = "import region; verb main() -> Int { return actus_region_close[ u32 ](region: ins value); }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "fixture should lex without errors: {errors:?}");
    let program = parse(tokens).expect("private bridge fixture should parse");
    assert!(
        analyze_with_imports(&program, &ModuleResolver::new(std_root())).is_err(),
        "private region bridge must remain inaccessible"
    );
}

/// The diagnostic code of analysing `declarations` with the region module open, or `accepted`.
fn region_outcome(declarations: &str) -> String {
    let source = format!(
        "import {{ open region }};\n\
         verb both(ins a: Region[u32], abs b: Region[u32]) -> Int {{ return 0; }}\n\
         verb two(ins a: Region[u32], ins b: Region[u32]) -> Int {{ return 0; }}\n\
         verb sink(dat r: Region[u32]) -> Int {{ return 0; }}\n\
         verb peek(abs r: Region[u32]) -> abs Region[u32] {{ return r; }}\n\
         struct Holder {{ abs r: Region[u32], }}\n\
         struct Own {{ erg r: Region[u32], }}\n\
         {declarations}\nverb main() -> Int {{ return 0; }}\n"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "fixture should lex without errors: {errors:?}");
    let program = parse(tokens).expect("fixture should parse");
    match analyze_with_imports(&program, &ModuleResolver::new(std_root())) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => actus::diagnostics::module_diagnostic(&error).code().to_owned(),
    }
}

fn assert_region_outcomes(cases: &[(&str, &str, &str)]) {
    for (label, declarations, expected) in cases {
        assert_eq!(region_outcome(declarations), *expected, "{label}");
    }
}

const SOURCE_BUFFER: &str = "erg source: Buffer = Buffer[4];";

/// REQ-VIEW-0085
#[test]
fn an_abs_region_reads_but_cannot_mutate_publish_evict_or_reuse_the_region() {
    let write = format!(
        "verb f(abs r: Region[u32]) -> Result[Int, RegionError] {{ {SOURCE_BUFFER} \
         return region_write(region: ins r, index: 0u64, source: abs source); }}"
    );
    let remap = "meta effect(\"allocation\") verb f(abs r: Region[u32]) -> Result[u64, RegionError] { \
                 erg b: Buffer = Buffer[4]; \
                 return region_remap(region: ins r, backing: dat b, window_start: 0u64, window_count: 1u64); }";
    assert_region_outcomes(&[
        (
            "read",
            "verb f(abs r: Region[u32]) -> Result[Int, RegionError] { return region_dirty(region: abs r); }",
            "accepted",
        ),
        ("mutate", &write, "E1016"),
        (
            "publish",
            "verb f(abs r: Region[u32]) -> Result[u64, RegionError] { return region_publish(region: ins r); }",
            "E1016",
        ),
        (
            "cancel",
            "verb f(abs r: Region[u32]) -> Result[Int, RegionError] { return region_cancel(region: ins r); }",
            "E1016",
        ),
        (
            "close",
            "verb f(abs r: Region[u32]) -> Result[Int, RegionError] { return region_close(region: ins r); }",
            "E1016",
        ),
        ("remap", remap, "E1016"),
        (
            "pin",
            "verb f(abs r: Region[u32]) -> Result[Int, RegionError] { return region_pin(region: ins r); }",
            "E1016",
        ),
        ("hand over", "verb f(abs r: Region[u32]) -> Int { return sink(r: dat r); }", "E1010"),
    ]);
}

/// REQ-VIEW-0086
#[test]
fn an_ins_region_is_the_exclusive_loan_that_mutates_and_publishes() {
    let update = format!(
        "verb update(ins r: Region[u32]) -> Result[u64, RegionError] {{ {SOURCE_BUFFER} \
         erg written = region_write(region: ins r, index: 0u64, source: abs source)?; \
         return region_publish(region: ins r); }}"
    );
    let resumed = format!(
        "{update} verb f(erg r: Region[u32]) -> Result[u64, RegionError] {{ \
         erg published = update(r: ins r)?; return region_logical_length(region: abs r); }}"
    );
    assert_region_outcomes(&[
        ("write and publish through the loan", &update, "accepted"),
        ("the owner resumes after the loan", &resumed, "accepted"),
        (
            "a loan and a view of one region in one call",
            "verb f(erg r: Region[u32]) -> Int { return both(a: ins r, b: abs r); }",
            "E1065",
        ),
        (
            "two loans of one region in one call",
            "verb f(erg r: Region[u32]) -> Int { return two(a: ins r, b: ins r); }",
            "E1065",
        ),
        (
            "a loan passed on with a view of itself",
            "verb f(ins r: Region[u32]) -> Int { return both(a: ins r, b: abs r); }",
            "E1065",
        ),
        (
            "the loan cannot hand the region over",
            "verb f(ins r: Region[u32]) -> Int { return sink(r: dat r); }",
            "E1082",
        ),
    ]);
}

/// REQ-VIEW-0087
#[test]
fn a_region_view_cannot_escape_or_coexist_with_publication_aliasing_or_a_move() {
    assert_region_outcomes(&[
        (
            "an abs view returned as an owner",
            "verb f(abs r: Region[u32]) -> Region[u32] { return r; }",
            "E1018",
        ),
        (
            "an abs view of an owned region stored in a returned struct",
            "verb f(dat r: Region[u32]) -> Holder { return Holder { r: r, }; }",
            "E1018",
        ),
        (
            "an ins loan returned as an owner",
            "verb f(ins r: Region[u32]) -> Region[u32] { return r; }",
            "E1082",
        ),
        (
            "an ins loan stored in a returned view",
            "verb f(ins r: Region[u32]) -> Holder { return Holder { r: r, }; }",
            "E1018",
        ),
        (
            "publication while a view is live",
            "verb f(erg r: Region[u32]) -> Result[u64, RegionError] { abs v = ref r; \
             erg p = region_publish(region: ins r); return region_logical_length(region: abs v); }",
            "E1016",
        ),
        (
            "publication while a returned view is live",
            "verb f(erg r: Region[u32]) -> Result[u64, RegionError] { abs v = ref peek(r: abs r); \
             erg p = region_publish(region: ins r); return region_logical_length(region: abs v); }",
            "E1016",
        ),
        (
            "publication after the view's scope",
            "verb f(erg r: Region[u32]) -> Result[u64, RegionError] { { abs v = ref r; \
             erg n = region_logical_length(region: abs v)?; } return region_publish(region: ins r); }",
            "accepted",
        ),
        (
            "aliasing a loan and a view",
            "verb f(erg r: Region[u32]) -> Int { return both(a: ins r, b: abs r); }",
            "E1065",
        ),
        (
            "use after move",
            "verb f(erg r: Region[u32]) -> Result[Int, RegionError] { erg n = sink(r: dat r); \
             return region_dirty(region: abs r); }",
            "E1005",
        ),
        (
            "an owned region stored inside a borrowed view",
            "verb f(abs o: Own, erg r: Region[u32]) { o.r = r; }",
            "E1034",
        ),
    ]);
}

/// REQ-VIEW-0088
#[test]
fn a_mutable_region_loan_cannot_escape_its_call() {
    assert_region_outcomes(&[
        (
            "returned as an owner",
            "verb f(ins r: Region[u32]) -> Region[u32] { return r; }",
            "E1082",
        ),
        (
            "returned as a view",
            "verb f(ins r: Region[u32]) -> abs Region[u32] { return r; }",
            "E1066",
        ),
        (
            "stored in a returned view",
            "verb f(ins r: Region[u32]) -> Holder { return Holder { r: r, }; }",
            "E1018",
        ),
        (
            "stored in a returned owner",
            "verb f(ins r: Region[u32]) -> Own { return Own { r: r, }; }",
            "E1082",
        ),
    ]);
}

/// REQ-VIEW-0089
#[test]
fn a_live_region_view_prevents_remap_publication_cancellation_and_close() {
    let operations = [
        (
            "remap",
            "region_remap(region: ins r, backing: dat b, window_start: 0u64, window_count: 1u64)",
        ),
        ("publish", "region_publish(region: ins r)"),
        ("cancel", "region_cancel(region: ins r)"),
        ("close", "region_close(region: ins r)"),
    ];
    for (label, operation) in operations {
        let program = |view: &str| {
            format!(
                "meta effect(\"allocation\") verb f(erg r: Region[u32]) -> Result[Int, RegionError] {{ \
                 {view} erg b: Buffer = Buffer[4]; erg outcome = {operation}?; \
                 return region_dirty(region: abs r); }}"
            )
        };
        let while_viewed = program("abs v = ref r; erg n = region_dirty(region: abs v)?;");
        let after_view = program("{ abs v = ref r; erg n = region_dirty(region: abs v)?; }");
        assert_eq!(region_outcome(&while_viewed), "E1016", "{label} while a view is live");
        assert_eq!(region_outcome(&after_view), "accepted", "{label} after the view's scope");
    }
    assert_eq!(
        region_outcome("verb f(erg r: Region[u32]) -> Int { return two(a: ins r, b: ins r); }"),
        "E1065",
        "a second loan while the first is live"
    );
}

/// The region example of the guide returns the read of a branch's own binding
/// from a `case`, as a returned `case` and as a statement `case`.
///
/// BUG-0258
#[test]
fn a_case_branch_returns_the_read_of_its_own_binding() {
    let read_first = |case: &str, end: &str| {
        format!(
            "meta effect(\"allocation\") verb read_first(dat backing: Buffer) -> Result[Int, RegionError] {{ \
             erg opened = region_open[u32](backing: dat backing, logical_length: 1048576u64, \
             window_start: 0u64, window_count: 16u64); \
             {case} dat opened {{ Result.Err(error) => {{ return Err(error); }}, \
             Result.Ok(region) => {{ erg destination: Buffer = Buffer[4]; \
             erg result = region_read[u32](region: abs region, index: 0u64, destination: ins destination); \
             drop(region_close[u32](region: ins region)); return result; }}, }}{end} }}"
        )
    };
    assert_eq!(region_outcome(&read_first("return case", ";")), "accepted", "returned case");
    assert_eq!(region_outcome(&read_first("case", ";")), "accepted", "statement case");
}
