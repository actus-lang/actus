# Actus Alpha User Guide

This guide describes the implemented Alpha workflow. It does not describe
planned syntax or extension-platform features.

## 1. Create the package

An Alpha package has one `Actus.toml` manifest. The language edition is
explicitly `alpha`, and hosted applications use a `main` entry verb.

To create a new project directory, use:

```sh
actus new my_program
```

Use `actus init` when the directory already exists:

```sh
actus init --no-git
```

`new` and `init` create the initial manifest and `src/main.act`; they do not
compile or publish the project. A package that others import is a library:
`actus new my_library --lib` (or `actus init --lib`) writes `kind = "library"` and
`src/lib.act`, which opens the modules of the library, instead of
`src/main.act`. A library has no `main` verb and `actus run` and `actus build` refuse it. Git initialization is optional and is never
performed inside an existing parent repository.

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
```

`runtime = "std"` makes the hosted standard library available. Pass
`--runtime core` to `new` or `init` for a package without it.

The standard library needs no dependency entry: `runtime = "std"` supplies its
modules as `std::<module>` (`import std::io;`). A local package is a `path`
dependency, a library whose key names the package as a whole:

```toml
[dependencies]
board = { path = "../board" }
```

Run `actus lock` after changing dependencies. `actus lock --check` verifies
that the committed `Actus.lock` matches the manifest and package checksums. Only `actus lock`
and `actus add` (and `actus new` and `actus init` for a new project) write
`Actus.lock`; `check`, `build`, `run`
and `test` fail with `E1800` when a needed lockfile is missing.

## 2. Ownership at the call site

Roles are semantic contracts, not comments:

```actus compiles
import { open std::io };

meta effect("filesystem", "blocking")
verb transform(ins buffer: Buffer) -> Result[Int, IoError] {
    append(handle: ins buffer, byte: 10u8);
    return write(buffer: abs buffer);
}

verb consume(dat input: Buffer) -> Int {
    return buffer_length(buffer: abs input);
}

verb inspect(abs input: Buffer) -> Int {
    return buffer_length(buffer: abs input);
}

meta effect("filesystem", "blocking")
verb run() -> Result[Int, IoError] {
    erg buffer = Buffer[0];
    erg written = transform(buffer: ins buffer)?;
    inspect(input: abs buffer);
    consume(input: dat buffer);
    return Ok(written);
}

meta effect("filesystem", "blocking")
verb main() -> Int {
    erg result = run();
    return case dat result {
        Result.Ok(_) => 0,
        Result.Err(_) => 1,
    };
}
```

`erg` owns mutable storage, `abs` reads without consuming it, `ins` loans
exclusive mutation for the call and restores the caller, and `dat` transfers
terminal ownership. A view cannot outlive the owner it observes. The
compiler rejects use-after-move, mutation through a frozen view, aliased
exclusive loans, and double cleanup before native code generation.

### 2.1 Pure scalar call expressions

When a direct static call uses an explicit `abs` role with a pure scalar
expression, Actus may create the short-lived owner binding internally:

```actus compiles
verb read(abs value: u32) -> Int {
    return value as Int;
}

verb main() -> Int {
    erg index: u32 = 41u32;
    return read(value: abs (index + 1u32));
}
```

This applies to scalar arithmetic, casts, comparisons, bitwise expressions,
and bounded scalar indexing. Calls, views, mutation, aggregates, buffers,
resources, and ownership transfers remain explicit. The hidden binding is not
shown by the formatter or LSP, does not alter the caller's ownership state,
and uses the same deterministic cleanup and native lowering as an explicit
`erg` temporary.

## 3. Standard-library errors and cleanup

Fallible `std::io`, `std::fs`, and `std::path` operations return typed
`Result` or `Option` values. Runtime and operating-system statuses do not form
the application API. Use `?` when the enclosing verb returns a compatible
error:

```actus compiles
import { open std::fs, open std::io, open std::path };

meta effect("filesystem", "blocking")
verb read_file(abs path: Path) -> Result[Buffer, IoError] {
    erg contents = read_to_bytes(path: abs path)?;
    return Ok(contents);
}
```

Owned files, buffers, and paths are cleaned deterministically in reverse
declaration order. Early `return`, `break`, `continue`, and `?` unwind the
affected scopes. The native evidence is covered by `tests/fs.rs`,
`tests/std_io.rs`, `tests/buffer_cli.rs`, `tests/cli.rs`, and the Phase 19
application tests.

## 4. Modules and facades

Imports resolve through the package graph and a module's canonical facade.
For a directory module, the facade has the directory's name:

```text
library/std/src/io/io.act
library/std/src/io/reader.act
library/std/src/io/writer.act
```

The facade exposes sibling declarations with extensionless `open` entries.
External code can use only declarations exposed by that facade; sibling files
share the internal module scope. Missing facades, unknown siblings, duplicate
declarations, and direct facade bypasses produce deterministic diagnostics.
This also applies to the standard library: `std::io`, `std::fs`, and
`std::path` expose typed Actus wrappers, while their raw `unsafe extern "C"`
bridges remain private implementation declarations. Applications must call the
typed facade operation rather than a runtime bridge symbol.

### 4.1 Nested module trees

For a larger package, a directory may contain child directories. Every child
directory must have its own canonical facade, and the parent facade must open
the child explicitly:

```text
src/control/control.act
src/control/runtime/runtime.act
src/control/runtime/safety.act
src/main.act
```

```actus file=src/control/control.act
open runtime;
```

```actus file=src/control/runtime/runtime.act
open safety;
```

```actus file=src/control/runtime/safety.act
"""Returns the value that the control loop starts with."""
open verb control_value() -> Int {
    return 0;
}
```

The application imports only the parent:

```actus compiles file=src/main.act
import control;

verb main() -> Int {
    return control::control_value();
}
```

`runtime.act` is the canonical facade because its name matches its directory.
The parent controls the public boundary: declarations opened by `runtime.act`
become available through `control` only because `control.act` opens `runtime`.
Sibling implementation files share the child module's internal scope, but
private declarations do not cross the facade.

Valid application code uses `import control;` and `import std::io;` as
namespace bindings. Use qualified names such as `control::control_value()`
and `io::read_line(...)`. If unqualified access is intentional, put the opening
inside the unified import block:

```actus fragment
import {
    open control,
    open std::io,
};
```

A child directory that every facade on its path opens is part of the parent's
public boundary, so `import control::runtime;` is valid. It binds to the unit
that compiles the child (`control`), never to a second copy of it, and only the
declarations `runtime.act` opens are reachable through `runtime::` (ADR-0110).
These paths are invalid because they bypass a facade or address an
implementation file:

```actus fragment
import control::runtime::safety;   # a file, not a module
import control::runtime::runtime;  # the facade file itself
```

A child directory that its parent facade does not open is private to the
parent and cannot be imported from outside it.

A facade can also open a file or child directory for its unit only:

```actus compiles
# src/control/runtime/runtime.act
open safety;          # public: reachable from other units
open unit checks;     # reachable from every module of `control`, not outside it
```

Other modules of `control` import `control::runtime` as usual and reach the
declarations `checks.act` opens; another unit sees only `safety`
(ADR-0111). `unit` is a modifier only between `open` and a name, so
`open unit;` still opens a file named `unit.act`.

Use responsibility-specific child directories and keep one stable parent
facade for external consumers. The resolver, semantic analyzer, native linker,
formatter, LSP, and test runner all consume the same hierarchy.

### Package configuration

Packages may reserve `src/config/config.act` as a package-wide configuration
facade:

```text
src/
├── config/
│   ├── config.act
│   └── values.act
└── main.act
```

The facade may open configuration siblings, and normal package modules consume
its public constants with `import config;` and qualified names such as
`config::MAX_VALUE`. Configuration sources are
compile-time-only: they may expose typed constants and supporting type-level
declarations, but may not import domain/runtime modules or declare verbs.
Private constants remain private to the configuration subtree. `Actus.toml`
continues to own package, build, target, and runtime settings; source
configuration is for typed compile-time policy values only. The formatter,
LSP, semantic checker, and test runner use the same facade boundary.

## 5. Monotonic time

Hosted projects can opt into the typed `std::time` facade with
`[build] runtime = "std"` and `import std::time;`. This binds the `time`
namespace; use names such as `time::now()` and `time::Duration`. For
unqualified access, write `import { open std::time };`. The facade provides
`Instant`, `Duration`, `Deadline`, checked integer conversions and arithmetic,
`delay`, `sleep`, and caller-owned one-shot or periodic timers. It does not
provide wall-clock, calendar, timezone, or platform clock APIs.

```actus compiles
import { open std::time };

meta effect("clock")
verb main() -> Int {
    erg started: Instant = now();
    erg budget: Duration = duration_nanos(nanos: 1000000u64);
    erg deadline = deadline_after(start: abs started, duration: abs budget);
    return case dat deadline {
        Result.Ok(value) => if expired(deadline: abs value) { 1 } else { 0 },
        Result.Err(_) => 2,
    };
}
```

All provider conversions and arithmetic are checked and integer-only. A
freestanding target must provide an explicit compatible provider contract;
the hosted provider is never linked implicitly. See
`docs/runtime/monotonic-time.md`, `docs/library/std-api-index.md`, and
`examples/monotonic_time/` for the complete surface and executable evidence.

## 6. Check, build, run, test, format, and watch

After installing an Actus Alpha release, the user-facing workflow is:

```sh
actus new my_program
cd my_program
actus check --strict
actus build --strict --emit exe -o target/hello
actus run
actus test --strict
actus fmt --check
actus watch --once
```

`check` validates without emitting native code. `build` emits an object or
executable, `run` removes its temporary executable after execution, `test`
discovers Actus `meta test` verbs, `fmt --check` rejects formatting drift, and
`watch --once` performs one deterministic change check. `--strict` is accepted
by `check`, `build`, and `test`; it is not an option for `run`, `fmt`, or
`watch`.

The real application workflow and exact output/exit-code assertions are in
`tests/applications.rs` and `docs/language/alpha-application-workflow.md`.
The CLI command and rejection matrix is in `tests/cli_workflow.rs` and
`tests/cli_strict.rs`.

The compiler-backed editor contract is documented in
`docs/language/lsp-protocol.md`. It defines the `actus lsp` lifecycle,
versioned response metadata, result states, cancellation behavior, and the
cross-platform URI/source-location rules used by all supported clients.

### Repository contributor bootstrap

The repository currently bootstraps the compiler from Rust. Contributors who
are working from a checkout may use the equivalent form below:

```sh
cargo run --bin actus -- check examples/hello.act --strict
```

This command is for work on the compiler, not an installation requirement.
[Installing a release](../guide/workflow/project-setup.md#installing-a-release)
gives the installers for Linux, macOS and Windows.

## 7. Supported Alpha boundary

The hosted Alpha target is selected with `target = "host"`. The compiler
derives the host-native executable format, path conventions, and linker
contract. Linux application evidence is recorded in Phase 19; macOS and
Windows application evidence is supplied by their GitHub Actions runners.
Bare-metal substitutions and unavailable host services are explicitly
deferred until a target-specific contract is accepted.

The current Alpha language surface includes structs, enums, generic static
dispatch, ownership roles, deterministic cleanup, typed I/O and filesystem
APIs, paths, bounded arrays, packed layouts, checked casts, relational,
logical, equality, remainder, bitwise, and shift operators. Unsupported or
experimental behavior must not be inferred from this list; consult the
corresponding ADR and tests.

### Generic type identity

Actus treats a nominal generic application as one structural type identity
defined by its declaration name and ordered type arguments. Source locations,
facade paths, and display formatting do not create additional types. The same
`Result[Int, IoError]` remains one type when it crosses a parent facade, a
nested facade, or multiple call sites.

Different ordered arguments remain different types. `Result[Int, IoError]`
does not unify with `Result[u32, IoError]`, even when their rendered names are
similar in diagnostics.

Ownership roles remain part of the call and ABI contract. The compiler may use
the structural identity `Option[PathComponent]` for semantic reuse while the
native backend retains an ABI-aware name such as `Option[abs PathComponent]`.
Source code continues to use ordinary generic syntax and explicit `erg`, `abs`,
`dat`, and `ins` roles.

## 8. Accepted and rejected evidence

Accepted native examples live under `examples/`. Positive and negative
compiler behavior is covered by the organized suites under `tests/semantic/`,
`tests/codegen/`, `tests/cli*.rs`, `tests/fs.rs`, `tests/std_io.rs`, and
`tests/frontend_*`. Standard-library Actus fixtures live under
`library/std/tests/` and are discovered as `meta test` sources; they do not contain
Rust implementation logic.

Every documented command in this guide has a corresponding CLI, application,
or conformance test. A command or language guarantee must not be added here
until its implementation and evidence exist.
