use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::configuration::CompilerConfiguration;
use crate::project::artifact_metadata::{metadata_path, symbols_path, write_metadata};
use crate::scratch::{ScratchDirectory, directory_of, undisturbed};

use super::emission::EmittedObject;
use super::options::EmitKind;

/// Makes the artifact and its two sidecars in a directory of its own beside `output` and puts
/// them in place when all of them are complete. The error is the complete line to print: a
/// toolchain failure prints as its own diagnostic, every other failure as `error: message`.
///
/// REQ-CLI-0035, REQ-CLI-0036
pub(super) fn write_artifact(
    input: &str,
    output: &Path,
    object: EmittedObject,
    emit: EmitKind,
    configuration: &CompilerConfiguration,
) -> Result<(), String> {
    let parent = directory_of(output);
    let name = output
        .file_name()
        .ok_or_else(|| format!("error: `{}` does not name a file to write", output.display()))?;
    let plain = |error: String| format!("error: {error}");
    fs::create_dir_all(parent)
        .map_err(|error| plain(format!("cannot create `{}`: {error}", parent.display())))?;
    let scratch = ScratchDirectory::next_to(parent, ".actus-build")
        .map_err(|error| plain(error.to_string()))?;
    let made = scratch.join(name);
    if matches!(emit, EmitKind::Executable) {
        let mut object_name = OsString::from(name);
        object_name.push(".root.o");
        let object_path = scratch.join(object_name);
        write_object(&object_path, &object).map_err(plain)?;
        crate::codegen::link_objects(&[&object_path], &made, configuration).map_err(|error| {
            error.report().unwrap_or_else(|| plain(format!("cannot link `{input}`: {error}")))
        })?;
    } else {
        write_object(&made, &object).map_err(plain)?;
    }
    super::object_manifest::write(&symbols_path(&made), &object).map_err(plain)?;
    write_metadata(&made, configuration).map_err(|error| plain(error.to_string()))?;
    undisturbed(|| put_in_place(&made, output, emit))
        .map_err(|error| plain(format!("cannot write `{}`: {error}", output.display())))
}

/// Moves the artifact `made` and its sidecars to `output`. The metadata says that the artifact
/// is of this build, so the old one goes first and the new one comes last.
fn put_in_place(made: &Path, output: &Path, emit: EmitKind) -> io::Result<()> {
    match fs::remove_file(metadata_path(output)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    if matches!(emit, EmitKind::Object) && output.is_symlink() {
        // An object is written to the file that a link at its path names.
        fs::copy(made, output)?;
    } else {
        fs::rename(made, output)?;
    }
    fs::rename(symbols_path(made), symbols_path(output))?;
    fs::rename(metadata_path(made), metadata_path(output))
}

fn write_object(path: &Path, object: &EmittedObject) -> Result<(), String> {
    fs::write(path, &object.bytes)
        .map_err(|error| format!("cannot write `{}`: {error}", path.display()))
}

/// The output of a build without `-o`: the file name of the source with the extension of the
/// artifact in place of its own, below `capsula`.
///
/// REQ-CLI-0037
pub(super) fn default_output(
    input: &str,
    emit: EmitKind,
    configuration: &CompilerConfiguration,
) -> PathBuf {
    let extension = if matches!(emit, EmitKind::Object) { ".obj" } else { ".bin" };
    let mut name = Path::new(input).file_stem().unwrap_or_default().to_owned();
    name.push(extension);
    configuration.capsula_target_directory().join(name)
}
