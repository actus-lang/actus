//! Unit tests of the configuration module: when a project needs a lockfile.

use super::{ActusLock, LockedPackage, RuntimeProfile, SourceLimitMode};

fn lock(runtime: RuntimeProfile, source_limits: SourceLimitMode) -> ActusLock {
    let mut lock = ActusLock::from_packages(Vec::new());
    lock.runtime = runtime;
    lock.source_limits = source_limits;
    lock
}

#[test]
fn a_core_lock_with_nothing_to_record_is_not_needed() {
    assert!(!lock(RuntimeProfile::Core, SourceLimitMode::Enabled).is_needed());
}

#[test]
fn a_freestanding_lock_with_nothing_to_record_is_not_needed() {
    assert!(!lock(RuntimeProfile::Freestanding, SourceLimitMode::Enabled).is_needed());
}

#[test]
fn the_std_runtime_needs_a_lock() {
    assert!(lock(RuntimeProfile::Std, SourceLimitMode::Enabled).is_needed());
}

#[test]
fn limitless_source_limits_need_a_lock() {
    assert!(lock(RuntimeProfile::Core, SourceLimitMode::Limitless).is_needed());
}

#[test]
fn a_dependency_needs_a_lock() {
    let package = LockedPackage {
        name: "helper".to_owned(),
        version: "0.1.0".to_owned(),
        source: Some("path".to_owned()),
        path: Some("../helper".to_owned()),
        checksum: None,
    };
    assert!(ActusLock::from_packages(vec![package]).is_needed());
}
