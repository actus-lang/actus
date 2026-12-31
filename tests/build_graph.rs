#[cfg(all(feature = "llvm", feature = "cranelift"))]
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
#[cfg(all(feature = "llvm", feature = "cranelift"))]
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(all(feature = "llvm", feature = "cranelift"))]
#[test]
fn backend_change_invalidates_generated_artifacts() {
    use std::fs;

    use actus::configuration::CompilerConfiguration;
    use actus::project::artifact_metadata::{
        invalidate_stale_artifact, metadata_path, write_metadata,
    };

    let root = std::env::temp_dir().join(format!("actus-build-graph-backend-{}", unique_suffix()));
    let cranelift_manifest = root.join("cranelift.toml");
    let llvm_manifest = root.join("llvm.toml");
    fs::create_dir_all(&root).expect("create metadata fixture root");
    fs::write(
        &cranelift_manifest,
        "[package]\nname = \"backend-metadata\"\nversion = \"0.1.0\"\n\n[build]\nbackend = \"cranelift\"\n",
    )
    .expect("write Cranelift manifest");
    fs::write(
        &llvm_manifest,
        "[package]\nname = \"backend-metadata\"\nversion = \"0.1.0\"\n\n[build]\nbackend = \"llvm\"\n",
    )
    .expect("write LLVM manifest");
    let cranelift = CompilerConfiguration::from_manifest(&cranelift_manifest)
        .expect("load Cranelift configuration");
    let llvm =
        CompilerConfiguration::from_manifest(&llvm_manifest).expect("load LLVM configuration");
    let artifact = cranelift.capsula_target_directory().join("backend.obj");
    fs::create_dir_all(artifact.parent().expect("artifact parent"))
        .expect("create artifact directory");
    fs::write(&artifact, b"cranelift-object").expect("write stale artifact");
    write_metadata(&artifact, &cranelift).expect("write Cranelift metadata");
    assert!(metadata_path(&artifact).is_file());
    invalidate_stale_artifact(&artifact, &llvm).expect("backend change should invalidate artifact");
    assert!(!artifact.exists());
    assert!(!metadata_path(&artifact).exists());
    let _ = fs::remove_dir_all(root);
}
