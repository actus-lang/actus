use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::configuration::CompilerConfiguration;
use crate::project::artifact_metadata::{metadata_path, symbols_path, write_metadata};
use crate::scratch::{ScratchDirectory, directory_of, named_file, undisturbed};

use super::emission::EmittedObject;
use super::options::EmitKind;

/// Makes the artifact and its two sidecars in directories of its own and puts them in place when
/// all of them are complete: the artifact at the file that `output` names, also through a symbolic
/// link, and the sidecars beside `output`. The error is the complete line to print: a toolchain
/// failure prints as its own diagnostic, every other failure as `error: message`.
///
/// REQ-CLI-0035, REQ-CLI-0036, REQ-CLI-0039
pub(super) fn write_artifact(
    input: &str,
    output: &Path,
    object: EmittedObject,
    emit: EmitKind,
    configuration: &CompilerConfiguration,
) -> Result<(), String> {
    let plain = |error: String| format!("error: {error}");
    let unwritten =
        |error: io::Error| plain(format!("cannot write `{}`: {error}", output.display()));
    let place = named_file(output).map_err(unwritten)?;
    let own = OwnPlace::beside(&place).map_err(plain)?;
    if matches!(emit, EmitKind::Executable) {
        let mut object_path = own.made.clone().into_os_string();
        object_path.push(".root.o");
        let object_path = PathBuf::from(object_path);
        write_object(&object_path, &object).map_err(plain)?;
        crate::codegen::link_objects(&[&object_path], &own.made, configuration).map_err(
            |error| {
                error.report().unwrap_or_else(|| plain(format!("cannot link `{input}`: {error}")))
            },
        )?;
    } else {
        write_object(&own.made, &object).map_err(plain)?;
    }
    let described = OwnPlace::beside(output).map_err(plain)?;
    super::object_manifest::write(&symbols_path(&described.made), &object).map_err(plain)?;
    write_metadata(&described.made, configuration).map_err(|error| plain(error.to_string()))?;
    undisturbed(|| put_in_place((&own.made, &place), (&described.made, output))).map_err(unwritten)
}

/// The path at which a file is made before it takes its place: it has the same name and lies on the
/// same file system, in a directory of the command.
struct OwnPlace {
    _directory: ScratchDirectory,
    made: PathBuf,
}

impl OwnPlace {
    fn beside(place: &Path) -> Result<Self, String> {
        let parent = directory_of(place);
        let name = place
            .file_name()
            .ok_or_else(|| format!("`{}` does not name a file to write", place.display()))?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create `{}`: {error}", parent.display()))?;
        let directory = ScratchDirectory::next_to(parent, ".actus-build");
        let directory = directory.map_err(|error| error.to_string())?;
        Ok(Self { made: directory.join(name), _directory: directory })
    }
}

/// Moves the artifact `made` to its `place`, and the sidecars of `described` beside `output`. The
/// metadata says that the artifact is of this build, so the old one goes first and the new one
/// comes last.
fn put_in_place(
    (made, place): (&Path, &Path),
    (described, output): (&Path, &Path),
) -> io::Result<()> {
    match fs::remove_file(metadata_path(output)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    fs::rename(made, place)?;
    fs::rename(symbols_path(described), symbols_path(output))?;
    fs::rename(metadata_path(described), metadata_path(output))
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
