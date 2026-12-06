//! The sources of the library template of `actus new --lib` and
//! `actus init --lib` (ADR-0140, REQ-PKG-0063).

use std::fs;
use std::path::Path;

const LIBRARY_ROOT: &str = "\"\"\"\nRoot of the library: it opens the modules the library exports.\n\"\"\"\n\n\"\"\"Re-export the example module of whole-number helpers.\"\"\"\nopen numbers;\n";

const MODULE_FACADE: &str = "\"\"\"\nThe `numbers` module: whole-number helpers.\n\nThe facade is the public gateway of the module. It opens the declarations of\nits sibling files that other modules may use.\n\"\"\"\n\n\"\"\"Re-export the increment operation.\"\"\"\nopen increment;\n";

const MODULE_VERB: &str = "\"\"\"\nAdds one to a whole number.\n\nInputs: `value` is observed; the caller keeps it unchanged.\nOutputs: `value` plus one.\nErrors: none.\nSide effects: none.\n\"\"\"\nopen verb increment(abs value: Int) -> Int {\n    return value + 1;\n}\n";

const MODULE_TEST: &str = "\"\"\"\nChecks that `increment` adds one to its input.\n\nInputs: none.\nOutputs: zero when the sum is correct.\nErrors: none.\nSide effects: none.\n\"\"\"\nmeta test\nverb increment_adds_one() -> Int {\n    return increment(value: abs 1) - 2;\n}\n";

/// Writes the library root `lib.act` and the example module `numbers` with its
/// facade, one documented open verb and a test in the module's `tests`
/// directory, below `source`.
pub(super) fn write_library_sources(source: &Path) -> Result<(), String> {
    let files = [
        ("lib.act", LIBRARY_ROOT),
        ("numbers/numbers.act", MODULE_FACADE),
        ("numbers/increment.act", MODULE_VERB),
        ("numbers/tests/increment.act", MODULE_TEST),
    ];
    for (relative, text) in files {
        let path = source.join(relative);
        let directory = path.parent().unwrap_or(source);
        fs::create_dir_all(directory)
            .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
        fs::write(&path, text).map_err(|error| format!("cannot write src/{relative}: {error}"))?;
    }
    Ok(())
}
