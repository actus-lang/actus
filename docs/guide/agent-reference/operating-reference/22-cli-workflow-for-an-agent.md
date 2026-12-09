# Complete reference details

This page preserves the complete technical detail for this source section. The shorter handbook pages explain the subject first in everyday language.

## 22. CLI workflow for an agent

### Create and initialize

```sh
actus new my_program
actus new my_program --runtime core
actus init --no-git
actus new my_library --lib
actus init --lib
```

`new` creates a project directory. `init` initializes an existing directory.
`--lib` creates a library (`kind = "library"`, root `src/lib.act`, no `main`
verb); `actus run` and `actus build` refuse a library (`E1807`).
Both select the hosted `std` runtime profile unless `--runtime core` is given.
The options of `new` may come before or after the name (`actus new --lib
my_library` and `actus new my_library --lib` are the same command), and those
of `init` in any order; an unknown option or a second name is a usage error
with exit status 2, and no project is created.
Neither command should be assumed to compile or publish code.

### Validate and build

```sh
actus check
actus check --strict
actus build --emit obj -o target/program.o
actus build --emit exe -o target/program
actus build --strict --emit exe -o target/program
actus run
```

`check` validates source without producing a final native artifact. `build`
emits an object or executable. `run` builds a temporary executable, runs it,
returns its exit code, and removes the temporary executable.

To read the result of `check` in a program, run `actus check --format json`: it
writes one JSON document on standard output and nothing on standard error. See
[Check, test, and build](../../workflow/check-test-and-build.md).
To learn what a diagnostic code means and how to fix it, run
`actus explain E####` (or `actus explain E#### --format json`); the entry is
embedded in the binary, so it needs no network and matches the compiler. See
[Check, test, and build](../../workflow/check-test-and-build.md).
To apply the `safe` fixes of a whole program, run `actus fix --dry-run` to read
the diff and `actus fix` to write it; a `review` fix is only listed. See
[Check, test, and build](../../workflow/check-test-and-build.md).
To check code before it is saved, pass its text on standard input with
`actus check --stdin-path <path>`; no source file is written.
To let an agent ask the compiler directly (diagnostics, a code's explanation, the
state of a binding at a line, a verb's signature), register `actus mcp --root <project>` as a
read-only stdio MCP server (`--root ${workspaceFolder}` in VS Code and Cursor). See
[Using Actus with an agent (MCP)](../../workflow/agent-protocol.md).

### Tests, formatting, lockfile, and watch

```sh
actus test
actus test --strict
actus fmt --check
actus fmt
actus lock
actus lock --check
actus watch --once
```

`actus lock` is the only command that writes `Actus.lock` (`actus new` and
`actus init` write it with a new project). When it is missing and the project
needs one (a dependency, the `std` runtime or `source_limits = "limitless"`),
`check`, `watch`, `build`, `run`, `test` and `publish` fail with `E1800` on
`Actus.lock`; run `actus lock`.

`--strict` is a release/conformance validation mode for supported `check`,
`build`, and `test` workflows. It validates fail-closed source, ownership,
architecture, documentation, target, lockfile, and execution contracts.
`check`, `build` and `test` validate the same files: every production `.act`
file under the package source root, each once, whether or not another file
imports it (`tests` directories and the `fixtures` and `snapshots` data
directories are not production source). A production file that does not lex
or parse is reported in strict mode with its lexical or parse error, even when
nothing imports it. On each file strict mode checks the
source limits and the documentation. The source limits count code lines only:
blank lines, `#` comments and `"""` documentation blocks do not count, so a
complete docstring never costs a line of the 500-line file budget or the
50-line function budget. The documentation check covers every public
declaration and every private verb: a verb or public declaration without a
`"""` block docstring fails with `E1840`, a docstring that contradicts an
ownership role with `E1844`, and one that promises a `Result` cannot fail with
`E1845`. The content contract (`E1841`, `E1842`: required contract parts and
short or restating summaries) is not enforced yet; it comes with phase 56.
Without `--strict` the documentation and the source size are not checked.
It is not an argument for `run`, `fmt`, or `watch`.
Every subcommand rejects an option it does not define with
``error: unknown option `--strict` for `actus run` `` and exit status 2; it never
treats an option-like argument as a file name. `run` forwards arguments after a
`--` separator to the program unchanged.

### Repository development commands

When working inside this Rust compiler checkout, use:

```sh
cargo run --bin actus -- check examples/hello.act --strict
cargo run --bin actus -- test --strict
```

The Cargo form is contributor/bootstrap workflow. It is not the end-user
installation model.

### Current systems-language capability status

The detailed capability and status reference (const generics, runtime-backed
logical regions, the array return ABI, nested places, native IR verification,
packed storage, explicit scalar reuse and the formatter and LSP parity) is kept
in one place: the [compiler capability reference](../../compiler/capability-reference.md).
Read it before relying on one of these capabilities from an agent workflow.
