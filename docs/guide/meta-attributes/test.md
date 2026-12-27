# `meta test`

`meta test` marks a verb as a test entry for `actus test`. The runner discovers
the marked verb, applies the requested module/file filters, compiles the test
artifact, and reports its process result.

```actus compiles file=src/main.act
import parser;

verb main() -> Int {
    erg line = Buffer[8];
    append(handle: ins line, byte: 44u8);
    return parser::field_count(line: abs line);
}
```

```actus file=src/parser/parser.act
"""
Counts the fields of a line that commas (byte 44) separate.

Inputs: `line` is observed.
Outputs: the number of fields; an empty line has none.
"""
open verb field_count(abs line: Buffer) -> Int {
    erg length = buffer_length(buffer: abs line);
    if length == 0 {
        return 0;
    }
    erg fields = 1;
    for erg index in 0..length {
        if line[index] == 44u8 {
            fields += 1;
        }
    }
    return fields;
}
```

```actus file=src/parser/tests/field_count_test.act
meta test
verb accepts_empty_input() -> Int {
    erg line = Buffer[0];
    return field_count(line: abs line);
}
```

## Scope and placement

A `meta test` verb applies to a verb declaration and lives in one of two
places (ADR-0121):

- **Module tests** live in the `tests` directory next to the module facade.
  `src/app/persistence/tests/*.act` tests the module `app::persistence`
  (`src/app/persistence/persistence.act`). The files are compiled as part of the
  module, so a module test sees the module's private declarations and the
  `open` declarations of its submodules and imports. It does not see a
  submodule's private declarations (`E1119`); the submodule's own `tests`
  directory tests those. The root unit has no `tests` directory: move its logic
  into a module, or test it from `tests/` through what it opens.
- **Project tests** live in `tests/*.act` at the project root. They test the
  program from outside and see only what any importer sees: the `open`
  declarations that facades export. Calling a private declaration is `E1109`.

All files of one `tests` directory share one namespace, so a helper verb,
struct or constant declared in one file is usable from the others. Declaring the
same name in two files is `E1106` and names both files. A `tests` directory
holds `.act` files only (a subdirectory named `fixtures` or `snapshots` is
ignored as test data), is never a module (a `tests/tests.act` facade is
`E1143`), and `actus build`, `actus run` and `actus check` ignore it. `actus fmt`
formats it.

The runner is the caller of a test and receives its exit status, so a test takes
no parameters and returns `Int`: 0 says that it passed. A test with parameters,
or with another result, fails alone (`E1026` for the result), and the other
tests of its directory run.

A `meta test` verb in any other source file is `E1144`, and an `.act` file in a
subdirectory of `tests/` (the old mirror layout) is `E1143`; both messages name
the module `tests` directory the test belongs in. The `--mirror` option no
longer exists.

A test is named `<module path>::<verb>` for a module test
(`app::persistence::accepts_header`) and `tests::<verb>` for a project test.

## Runtime and safety contract

`meta test` changes test discovery, not the semantics of the verb in a normal
build. It does not export private symbols, weaken ownership, or add a runtime
test framework to the program.

The test runner compiles one temporary executable for each test directory,
with a generated entry that runs the test chosen when the process starts, and
executes it once per test as a child process. A non-zero result, timeout,
signal, or failed compilation is a test failure; a failed compilation fails
every selected test of its directory and reports its diagnostic once. The
files of every test directory with a selected test are checked first, as
`actus check` checks them, also for `--list`: a fault in one of them stops the
run before a test starts.

## Filters

Tests can be selected by name, module, or source file:

```sh
actus test persistence --strict
actus test --module app::runtime --strict
actus test --file app/runtime/tests/cursor.act --strict
actus test --list
```

Use `--exact` when a filter must match exactly.

## Profiles

Without an option `actus test` uses the manifest's `[build] profile`, `debug`
when it names none. `--release` and `--profile <name>` select another profile
exactly as they do for `actus build`; runtime checks, fault injection and the
exit-status contract are the same in every profile, and the run header names a
profile other than `debug`:

```sh
actus test --release
actus test --profile size
```

## Constraints

- The attribute is valid only on supported test declarations.
- A test fixture must remain deterministic and focused.
- Fault injection is separate metadata and is allowed only under the test
  runner's controlled fault-injection configuration; it is not an application
  API.

