# Build manifests and runtime profiles: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 21. Build manifests and runtime profiles

The root manifest has this general shape:

```toml
[package]
name = "my_program"
version = "0.1.0"
edition = "alpha"
entry = "main"

[build]
target = "host"
profile = "debug"
runtime = "std"
native_module = "actus"
position_independent = true
# Optional: backend = "llvm" or backend = "cranelift"

[dependencies]
```

### Programs and libraries

`[package] kind` selects what the package is (ADR-0140):

- `kind = "program"`, or no `kind`: a program. `entry` names the entry verb
  (`main` by default; a freestanding target accepts another name, for example
  `entry = "start"`), and the root file is `<source_root>/main.act`.
- `kind = "library"`: a library. It has no entry verb, so `entry` together with
  `kind = "library"` is an error, and any other `kind` value is an error. The
  root file is `<source_root>/lib.act` (`src/lib.act` by default), a file of
  documented `open <module>;` lines that names the modules the library exports.
  A library needs no `verb main`.

```toml
[package]
name = "geometry"
version = "0.1.0"
edition = "alpha"
kind = "library"
```

```actus compiles
"""Root of the library: it opens the modules the library exports."""

"""Re-export the shapes module."""
open shapes;
```

`actus check` and `actus check --strict` start from the root file of the
package. For a library each `open <module>;` line of `lib.act` loads that module,
so a module that is missing or does not check fails the check, and `--strict`
adds the source findings of every production file as for a program.
`actus test` finds the `meta test` verbs of a library by the `tests`
directories, as for a program. `actus run` and `actus build` (and `actus watch
--build`) of a library are refused with `E1807`: ``Actus.toml: error[E1807] at
5:8: `geometry` is a library (kind = "library"): it has no main verb to run``,
exit status 1, and nothing is built. A package published to a registry must be a
library (`actus publish --package` refuses another kind).

`actus new <name> --lib` and `actus init --lib` create a library with the module
`numbers`, one documented open verb and a test; the project passes
`actus check --strict` and `actus test --strict` as created.

Use `runtime = "core"` or omit the standard-library opt-in when the package
must remain dependency-free. Use `runtime = "std"` for compiler-owned hosted
I/O, filesystem, and path modules.

The standard library needs no dependency entry: `runtime = "std"` supplies its
modules as `std::<module>` (`import std::io;`). A local package is a `path`
dependency, a library whose key names the package as a whole:

```toml
[dependencies]
board = { path = "../board" }
```

Run `actus lock` after changing dependencies. `actus lock --check` verifies
that `Actus.lock` agrees with the manifest and package checksums (sha256,
written `sha256:<hex>`). No other
command writes `Actus.lock`: a project with a dependency, the `std` runtime or
`source_limits = "limitless"` fails with `E1800` when it is missing.

The current hosted target is `host`. Target profiles are compiler/toolchain
configuration, not hard-coded language types. Future ARM Cortex, RISC-V,
STM32, RP, WASM, or other profiles must be added through target manifests and
backend/runtime contracts rather than by changing the meaning of `u32`,
`Buffer`, or `pack` in source.

The default native backend is LLVM. Most projects should omit `backend` and
accept that default. Set `backend = "llvm"` when making the choice explicit in
the project manifest, or set `backend = "cranelift"` when the compatibility
backend is required and the compiler was built with its feature. A manifest
selection is not a fallback declaration: an unavailable backend is rejected
before native emission.
