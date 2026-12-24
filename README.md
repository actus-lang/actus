# Actus

Actus is an experimental low-level systems programming language focused on explicit semantic roles, deterministic ownership, and a small compile-time safety core.

Read the complete [Actus Handbook](docs/guide/README.md) for language syntax, ownership, modules, standard-library APIs, compiler workflow, examples, and contributor guidance.

The project is in an early alpha stage. The current architecture is built around four roles:

- `erg` — an exclusive owned binding that may read, mutate, borrow, move, or be dropped;
- `abs` — a temporary shared read-only borrow;
- `dat` — a linear ownership transfer into a callee.
- `ins` — an exclusive call-scope loan that temporarily suspends the owner and
  returns exclusive mutation access when the call ends.

Strict conformance is the release-validation mode for the compiler and
standard library. Use `actus check --strict`, `actus build --strict`, and
`actus test --strict` to require fail-closed source, ownership, architecture,
documentation, target, lockfile, and execution validation. The non-strict
workflow remains available for interactive development, but is not release
evidence. See [ADR-0041](docs/decisions/ADR-0041-strict-actus-conformance.md)
and the [Phase 18 acceptance report](docs/roadmap/phase-18-acceptance-report.md).

Actus Alpha supports lexical borrows and single-origin `abs` returns. A
returned view is non-owning and remains tied to one caller owner; it cannot be
stored in a longer-lived structure. The compiler tracks borrow records,
derives `Frozen` and `Suspended` access states, and inserts deterministic
cleanup at scope boundaries.

## Project status

The language specification and compiler architecture are under active development. The compiler is being bootstrapped in Rust and emits native object files through the LLVM backend by default, with Cranelift retained as an explicit compatibility backend. The native alpha slice supports integer parameters and locals, arithmetic expressions, lexical scopes, loop control flow, integer returns, nested structs, field mutation, and struct methods. See [examples/structs_demo.act](examples/structs_demo.act) for a complete executable example.

Language style, module visibility, import conventions, and formatting rules are documented in [Actus Language Style and Conventions](docs/language/style-and-conventions.md).

Module implementation scope and facade-bounded public APIs are specified by
[ADR-0047](docs/decisions/ADR-0047-module-internal-scope-and-facade-visibility.md)
and tracked in the [Phase 20 roadmap](docs/roadmap/phase-20-module-visibility-and-facade-boundaries.md).

The verified Alpha package, ownership, standard-library, and CLI workflow is
documented in the [Alpha User Guide](docs/language/alpha-user-guide.md).

New projects use the dependency-free `core` runtime by default. To opt into
the compiler-owned standard library, select it when creating the project:

```sh
actus new my_program --runtime std
cd my_program
actus check
actus build --emit exe
```

The equivalent manifest setting is:

```toml
[build]
runtime = "std"
```

The compiler resolves canonical imports such as `std::io` from the packaged
standard library. It does not require copying `library/std` into the project
or adding an absolute host path. Freestanding runtime templates remain
target-aware work for the embedded capability gate.

The implemented operator, checked-cast, and bounded-indexing contracts are
listed in the [operator reference](docs/language/operators.md).

Actus is designed to provide C-level control through raw pointers, MMIO,
precise layouts, and inline assembly behind explicit `unsafe` boundaries,
while keeping ownership and borrowing checks active in safe code. See
[ADR-0012](docs/decisions/ADR-0012-low-level-primitives-and-unsafe-boundaries.md)
for the accepted low-level design.

## Install

Linux x86-64 and macOS arm64:

```sh
curl -fsSL https://actus-lang.org/install.sh | sh
```

Windows x86-64 (PowerShell):

```powershell
irm https://actus-lang.org/install.ps1 | iex
```

The installer downloads the latest release archive, checks it against the
release's `SHA256SUMS`, installs it under `~/.actus` (`%LOCALAPPDATA%\Actus`
on Windows) and adds it to `PATH`. See
[Installing a release](docs/guide/workflow/project-setup.md#installing-a-release)
for versions, locations and removal.

On Windows, linking a program needs the MSVC and Windows SDK libraries: install
"Build Tools for Visual Studio" with the "Desktop development with C++"
workload, or run from a Developer Command Prompt. Actus links with its own
bundled LLD.

## Build and run

Build the compiler and run the introductory example through the frontend:

```sh
cargo run -- check examples/hello.act
```

Emit a native object file:

```sh
cargo run -- build examples/hello.act --emit obj -o examples/hello.o
```

Build a native executable directly through the system linker:

```sh
cargo run -- build examples/hello.act --emit exe -o examples/hello
./examples/hello
echo $?
```

Build and execute a temporary native binary without keeping the artifact:

```sh
cargo run -- run examples/loop_ssa.act
```

The command returns the Actus program's exit code and removes its temporary executable
and everything that the build made for it.

The example returns `42`. Object files and native executables are local build artifacts and are excluded from version control.

### Toolchain configuration

Basic project build settings are read from the root `Actus.toml` manifest. The linker can be overridden without changing source code by setting `ACTUS_LINKER`:

```toml
[package]
name = "my_program"
version = "0.1.0"
entry = "main"
```

```sh
ACTUS_LINKER=clang cargo run -- build examples/hello.act --emit exe -o examples/hello
```

The default linker is `cc`. Hosted executables currently require the configured entry verb to be `main`; custom entry symbols will be supported with a future freestanding/linker-target configuration. Language semantics, ownership rules, and borrow safety are not configurable project options.

Native libraries can be supplied through manifest-relative search paths:

```toml
[build]
library_paths = ["native"]

[[build.libraries]]
name = "example"
kind = "static"
```

Foreign C declarations must use an explicit unsafe boundary:

```act
unsafe extern "C" verb rand() -> Int;
```

The initial C boundary supports `Int` values and `Buffer` pointers. `abs` and
`dat` are restricted to opaque resource pointers; `ins` uses the same native
pointer representation while its exclusive-loan contract is enforced before
code generation. Foreign pointer returns are owned by the Actus caller.
Unsupported layouts are rejected before linking.

The ownership extensions are specified in
[ADR-0020](docs/decisions/ADR-0020-exclusive-call-scope-loans-and-instrumental-role.md)
and
[ADR-0021](docs/decisions/ADR-0021-single-origin-views-and-caller-scope-borrow-propagation.md).

Run the complete test suite with:

```sh
cargo test
```

## Design

See [MANIFESTO.md](MANIFESTO.md) for the ownership model, borrow rules, cleanup semantics, syntax direction, and compiler roadmap.

## Open source

Actus is open-source software released under either the MIT License or the
Apache License, Version 2.0, at the recipient's option. Contributions, design
discussions, and implementation feedback are welcome as the language evolves.

## License

Copyright (c) 2026 Giorgi Magradze

Licensed under either the [MIT License](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at the recipient's option. The Actus and
Actus names and logos are governed separately by [TRADEMARKS.md](TRADEMARKS.md).
