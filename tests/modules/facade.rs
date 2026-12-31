use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::modules::{ModuleError, ModuleResolver, exports_module};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let stamp = unique_suffix();
        let root = std::env::temp_dir().join(format!("actus-facade-{stamp}"));
        fs::create_dir_all(&root).expect("create fixture root");
        Self { root }
    }

    fn write(&self, relative: &str, source: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture parent");
        fs::write(path, source).expect("write fixture source");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn facade_reexports_open_sibling_symbols() {
    let fixture = Fixture::new();
    fixture.write("driver/gpio/gpio.act", "open registers;");
    fixture.write(
        "driver/gpio/registers.act",
        "open struct GpioBank { base_address: Int, } struct RawHardwareOffset { offset: Int, }",
    );

    let exports = exports_module(&ModuleResolver::new(&fixture.root), "driver::gpio")
        .expect("facade export should resolve");

    assert!(exports.contains("struct", "GpioBank"));
    assert!(!exports.contains("struct", "RawHardwareOffset"));
}

#[test]
fn facade_reexports_open_child_module_symbols() {
    let fixture = Fixture::new();
    fixture.write("app/app.act", "open runtime;");
    fixture.write("app/runtime/runtime.act", "open api;");
    fixture.write(
        "app/runtime/api.act",
        "open verb start() -> Int { return private_helper(); } verb private_helper() -> Int { return 7; }",
    );

    let exports = exports_module(&ModuleResolver::new(&fixture.root), "app")
        .expect("parent facade should aggregate child exports");

    assert!(exports.contains("verb", "start"));
    assert!(!exports.contains("verb", "private_helper"));
}

#[test]
fn facade_reexports_open_sibling_facade_symbols() {
    let fixture = Fixture::new();
    fixture.write("app/app.act", "open runtime;");
    fixture.write("app/runtime.act", "open api;");
    fixture.write(
        "app/api.act",
        "open verb start() -> Int { return 7; } verb private_helper() -> Int { return 0; }",
    );

    let exports = exports_module(&ModuleResolver::new(&fixture.root), "app")
        .expect("nested sibling facade exports should resolve");

    assert!(exports.contains("verb", "start"));
    assert!(!exports.contains("verb", "private_helper"));
}

#[test]
fn closed_child_module_is_not_reexported_by_parent_facade() {
    let fixture = Fixture::new();
    fixture.write("app/app.act", "");
    fixture.write("app/runtime/runtime.act", "open api;");
    fixture.write("app/runtime/api.act", "open verb start() -> Int { return 7; }");

    let exports = exports_module(&ModuleResolver::new(&fixture.root), "app")
        .expect("parent facade should resolve without opening the child");

    assert!(!exports.contains("verb", "start"));
}

#[test]
fn rejects_duplicate_exports_from_two_child_siblings() {
    let fixture = Fixture::new();
    fixture.write("app/app.act", "open runtime;");
    fixture.write("app/runtime/runtime.act", "open first; open second;");
    fixture.write("app/runtime/first.act", "open verb start() -> Int { return 1; }");
    fixture.write("app/runtime/second.act", "open verb start() -> Int { return 2; }");

    let error = exports_module(&ModuleResolver::new(&fixture.root), "app")
        .expect_err("duplicate child exports must be rejected");
    let ModuleError::SymbolCollision { symbol, first_module, second_module } = error else {
        panic!("expected child export collision");
    };
    assert_eq!(symbol, "verb `start`");
    assert_eq!(first_module, "app::runtime");
    assert_eq!(second_module, "app::runtime");
}

#[test]
fn rejects_parent_child_export_collision() {
    let fixture = Fixture::new();
    fixture.write("app/app.act", "open api; open runtime;");
    fixture.write("app/api.act", "open verb start() -> Int { return 1; }");
    fixture.write("app/runtime/runtime.act", "open api;");
    fixture.write("app/runtime/api.act", "open verb start() -> Int { return 2; }");

    let error = exports_module(&ModuleResolver::new(&fixture.root), "app")
        .expect_err("parent and child export collisions must be rejected");
    let ModuleError::SymbolCollision { symbol, first_module, second_module } = error else {
        panic!("expected parent-child export collision");
    };
    assert_eq!(symbol, "verb `start`");
    assert_eq!(first_module, "app");
    assert_eq!(second_module, "app::runtime");
}

#[test]
fn unlisted_sibling_symbols_are_not_external_exports() {
    let fixture = Fixture::new();
    fixture.write("driver/gpio/gpio.act", "open registers;");
    fixture.write("driver/gpio/registers.act", "open struct GpioBank { base: Int, }");
    fixture.write("driver/gpio/internal_helpers.act", "open struct InternalOnly { code: Int, }");

    let exports = exports_module(&ModuleResolver::new(&fixture.root), "driver::gpio")
        .expect("facade export should resolve");

    assert!(exports.contains("struct", "GpioBank"));
    assert!(!exports.contains("struct", "InternalOnly"));
}

#[test]
fn facade_controls_performance_exports_as_well() {
    let fixture = Fixture::new();
    fixture.write("driver/gpio/gpio.act", "open implementations;");
    fixture.write(
        "driver/gpio/implementations.act",
        "open perform PublicRole for PublicType { } perform HiddenRole for HiddenType { }",
    );

    let exports = exports_module(&ModuleResolver::new(&fixture.root), "driver::gpio")
        .expect("performance exports should resolve");

    assert!(exports.contains("perform", "PublicRole for PublicType"));
    assert!(!exports.contains("perform", "HiddenRole for HiddenType"));
}

#[test]
fn parent_facade_preserves_generic_pack_constant_and_performance_exports() {
    let fixture = Fixture::new();
    fixture.write("device/device.act", "open runtime;");
    fixture.write("device/runtime/runtime.act", "open api;");
    fixture.write(
        "device/runtime/api.act",
        "open struct Packet[T] { item: T, } open pack Register { erg storage: u8; layout little; fields { erg ready: u1 at 0; } } open enum Mode { Ready, } open const LIMIT: u8 = 8u8; open verb make[T](erg item: T) -> Packet[T] { return Packet[T] { item: item, }; } open role Reader { verb read(abs self: Self) -> u8; } open perform Reader for Register { verb read(abs self: Register) -> u8 { return self.ready; } }",
    );

    let exports = exports_module(&ModuleResolver::new(&fixture.root), "device")
        .expect("parent facade should preserve child export categories");

    assert!(exports.contains("struct", "Packet"));
    assert!(exports.contains("pack", "Register"));
    assert!(exports.contains("enum", "Mode"));
    assert!(exports.contains("const", "LIMIT"));
    assert!(exports.contains("verb", "make"));
    assert!(exports.contains("role", "Reader"));
    assert!(exports.contains("perform", "Reader for Register"));
}

#[test]
fn facade_rejects_unknown_sibling_module() {
    let fixture = Fixture::new();
    fixture.write("driver/gpio/gpio.act", "open missing;");

    let error = exports_module(&ModuleResolver::new(&fixture.root), "driver::gpio")
        .expect_err("unknown sibling must be rejected");

    assert!(
        matches!(&error, ModuleError::UnknownSiblingModule { sibling, .. } if sibling == "missing")
    );
    assert_eq!(actus::diagnostics::module_diagnostic(&error).code(), "E1104");
}
