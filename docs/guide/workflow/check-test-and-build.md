# Check, test, and build

Use the narrowest command that answers the current question, then run the full
required checks before handoff.

```sh
actus check --strict
actus test --strict
actus build --strict --emit exe -o /tmp/program
```

Use the package manifest from the project root. Check validates source and
configuration, test runs the package's tests, and build emits native output for
the selected target and runtime.

## Libraries

A package with `kind = "library"` in `Actus.toml` is a library (ADR-0140). Its
root is `src/lib.act`, a file of `open <module>;` lines, and it has no `verb
main`. `actus check` and `actus check --strict` start from that root and load
every module it opens; `actus test` finds the tests of its modules as for a
program. `actus run` and `actus build` are refused with `E1807` (the package is a
library: it has no main verb to run or build) and exit status 1. `actus new
<name> --lib` creates one. See [Packages and the registry](packages.md) for
publishing a library and depending on one.

## Explain a diagnostic code

`actus explain <code>` prints the catalog entry of a diagnostic code: what the
code means, programs that trigger it and the fix. The catalog is part of the
`actus` binary, so the command works offline and matches the compiler that
prints the code.

```sh
actus explain E1140
actus explain E1005 --format json
```

The text shows the title, the explanation, the examples and the fixes; code is
indented by four spaces. With `--format json` the entry is one JSON document on
standard output with the fields `schema_version` (1), `command` (`"explain"`),
`code`, `title` (the title without the code) and `markdown` (the entry text,
unchanged). An argument that is not of the form `E####` (the letter is
upper case), a code without an entry, a retired code, a missing or second code
and an unknown option exit with 2 and plain text on standard error. The entries
are the files of `docs/language/diagnostics/`.

An agent that speaks the Model Context Protocol can ask the same question
through `actus mcp`; see [Using Actus with an agent (MCP)](agent-protocol.md).

## Machine-readable check output

`actus check --format json` writes the result as one JSON document on standard
output, for a script, a CI job or an agent. It writes nothing on standard
error, whether the check passes or fails, and it does not print the
`checked ... successfully` line. `--format human` is the default text.

```sh
actus check --format json
actus check --strict --format json src/main.act
```

The exit status is the same as without the option: 0 when the check passes, 1
when it reports an error. A usage error, such as `--format sarif` (only `human`
and `json` exist), a repeated `--format` or a missing value, exits with 2 and
prints plain text on standard error, because it is found before the format
applies.

```json
{
  "schema_version": 1,
  "command": "check",
  "input": "/home/you/hello/src/main.act",
  "strict": false,
  "success": false,
  "diagnostics": [
    {
      "code": "E1005",
      "severity": "error",
      "phase": "semantic",
      "message": "use of moved binding `first`",
      "explanation": null,
      "source_path": "/home/you/hello/src/main.act",
      "span": { "start": 81, "end": 86 },
      "start": { "line": 4, "column": 19 },
      "end": { "line": 4, "column": 24 },
      "suggestion": null,
      "related": [],
      "fixes": []
    }
  ]
}
```

Every key is snake_case. The top level holds:

- `schema_version`: 1. A field may be added without a new version; a field is
  never removed or renamed without one.
- `command`: `"check"`.
- `input`: the file that was checked, as the success line names it. When the
  configuration cannot be loaded before the entry file is known, it is the file
  or directory given, or the current directory.
- `strict`: whether `--strict` was given.
- `success`: `true` exactly when the exit status is 0.
- `diagnostics`: the findings, in the order the terminal prints them; empty
  when the check passes.

Each diagnostic holds `code` (the `E####` code, see
[the diagnostic catalog](../../language/diagnostics.md)), `severity`
(`error` or `warning`), `phase`, `message`, and these fields that can be
`null`:

- `explanation` and `suggestion`: `null` when the diagnostic has none.
- `source_path`: the file the diagnostic is about; `null` when it is about no
  file, such as an unreadable current directory.
- `span`: byte offsets, `start` inclusive and `end` exclusive, into the file
  named by `source_path`. `null` for a diagnostic about a whole file.
- `start` and `end`: the position of the two ends as a 1-based `line` and a
  1-based `column` counted in characters, the numbers the terminal prints after
  `at`. `null` when `span` is `null`.
- `related`: other places that explain the diagnostic, each with `message`,
  `source_path`, `span`, `start` and `end`. `start` and `end` are `null` when
  the text of that file is not at hand.

- `fixes`: the ways the tool can correct the program, `[]` when there is none.
  Each fix has a `title` (a short imperative such as `rename to `height``), an
  `applicability` and a list of `edits`. When a diagnostic has two fixes, they
  are alternatives: apply one, not both.
  - `applicability` is `safe` when applying the fix cannot change what the
    program means, so a tool may apply it automatically, or `review` when it
    changes behavior or removes code, so a person or an agent must look at it
    first. A tool applies only `safe` fixes on its own.
  - Each edit has `source_path` (the file, named like the diagnostic's own),
    `span`, `start` and `end` (as for the diagnostic; `start` and `end` are
    `null` when the text of that file is not at hand) and `replacement`, the
    text that takes the place of the bytes in `span`. An empty span is an
    insertion; an empty `replacement` is a deletion.

```json
"fixes": [
  {
    "title": "rename to `height`",
    "applicability": "safe",
    "edits": [
      {
        "source_path": "/home/you/hello/src/main.act",
        "span": { "start": 107, "end": 113 },
        "start": { "line": 7, "column": 41 },
        "end": { "line": 7, "column": 47 },
        "replacement": "height"
      }
    ]
  }
]
```

Three rules let a tool apply a fix without recomputing offsets:

- Every `span` is a byte range of the file as the check read it, before any
  edit of the fix is applied.
- No two edits of one fix in the same file overlap, and two insertions never
  share a position.
- The edits are sorted by `source_path` and then by `span.start`. Apply them
  from the last to the first, so an earlier edit never moves the offsets of a
  later one.

Applying a fix changes the file, so every other span in the document is stale
afterwards: run `check` again before using another fix. Today `check` offers
fixes for `E0003` (insert the one missing `;`, `)`, `]`, `}` or `,`), `E1012`,
`E1031` and `E1040` (rename to the one close name), `E1016` (write the role the
parameter declares), `E1151` (declare the local with `erg` and write `ins` at
the calls that relied on the old inference) and `E1046` and `E1047` (remove the
arm that can never run).

A failure that is not about a place in a file still has a code: an input file
that cannot be read is `E1105`, a current directory that cannot be read is
`E1800`, and a module that does not exist is `E1101`. The order of the keys in
an object carries no meaning; read them by name. See ADR-0127.

## Applying the safe fixes

`actus fix` applies the `safe` fixes of a whole program, in rounds, until none
is left (ADR-0135). It takes the arguments of `actus check` (`[file.act]`,
`--strict`, `--format`) and `--dry-run`.

```sh
actus fix --dry-run
actus fix
actus fix --format json
```

The semantic phase reports one error per check, so each round checks the
program, takes the safe fixes of its diagnostics in the order of their first
edit (source path, then span start), applies every fix that overlaps none taken
before it, and checks again. A fix with edits in several places, or in several
files, is applied whole or not at all. The rounds end when no safe fix is left,
when a round changes nothing, or after 1000 rounds, which is an error and
writes nothing.

The rounds work on copies in memory. When they end, each changed `.act` source
of the project is written once, through a temporary file in its directory that
replaces it. `actus fix` never applies a `review` fix: it lists each one with
its diagnostic, so a person or an agent decides. It never writes `Actus.toml`,
`Actus.lock`, a file outside the project directory, or a source of the
standard library or of a dependency recorded in `Actus.lock`; a safe fix in such
a source is listed with its file and the file stays as it is. It does not
reformat; run `actus fmt` afterwards.

With `--dry-run` nothing is written. The command prints a unified diff of every
file that would change, in path order, and the diagnostics that would remain.

The human output lists the fixes round by round, then the `review` fixes left
and the fixes not written, then a summary. The diagnostics that remain follow on
standard error as `actus check` prints them, and the output ends with the files
that changed (or would change) with the number of fixes applied to each:

```text
round 1: E1151 src/main.act:2:5: declare it with `erg`
applied 1 fix in 1 round
changed files:
  src/main.act: 1 fix
```

The exit status is 0 when no diagnostic remains after the fixes (or would,
with `--dry-run`), 1 when one remains, and 2 for a usage error.

With `--format json` the result is one JSON document on standard output and
nothing on standard error. The keys are snake_case and `schema_version` is 1:

- `command`: `"fix"`; `input`, `strict` and `dry_run` as given; `success`:
  `true` exactly when the exit status is 0; `error`: the failure that stopped
  the command (the round bound, a round that could not be applied, a file that
  could not be written), or `null`.
- `rounds`: the rounds that applied fixes, each with its `round` number and
  its `fixes`. A fix has `code`, `title`, `source_path`, `line` and `column`
  (of its diagnostic) and `edits`, each with `source_path`, `span` and
  `replacement`; the spans are those of the text the round checked.
- `review_fixes`: the `review` fixes left, in the same shape.
- `unwritten_fixes`: the safe fixes of sources the command does not write, in
  the same shape with a `reason`.
- `files_changed`: the files that changed or would change, each with
  `source_path` and the number of `fixes` applied to it.
- `diff`: with `--dry-run`, the unified diff as one string; otherwise `null`.
- `diagnostics`: the diagnostics that remain, as in the `check` document.

## Checking source that is not saved

`actus check --stdin-path <path>` reads all of standard input as the text of
the `.act` file `<path>` and checks the project as if that text were the file.
It is for an editor or an agent that has code that is not on disk yet.

```sh
printf 'verb main() {\n}\n' | actus check --stdin-path src/main.act
actus check src/main.act --stdin-path src/shapes/circle.act < circle.act
```

- Without a file argument, `<path>` is the input, exactly as `actus check
  <path>` treats a file, including a file inside a module. With a file
  argument, that file is the input and the text replaces `<path>` wherever the
  check reads it: its module, its facade and its siblings, and the strict
  checks on the package's files.
- `<path>` may be a file that does not exist yet, if its directory does. A
  facade that opens it finds it; a directory that does not exist is not
  created in the check.
- Diagnostics name `<path>` as they name a file on disk, and their positions
  are positions in the text from standard input.
- Only `.act` files are replaced. `Actus.toml` and `Actus.lock` are always read
  from disk, and the project is the one that governs `<path>`.
- The check writes no source: the file on disk is not read for `<path>` and is
  not changed, and no temporary file is created. As for any `actus check`, a
  missing `Actus.lock` is never created; a project that needs one fails with
  `E1800` until `actus lock` has written it.
- Standard input that is not valid UTF-8 is `E1105` on `<path>`. A missing
  value or a repeated `--stdin-path` is a usage error that exits with 2.
- It works with `--strict` and `--format json`.

## Focused tests and internal fixtures

`actus test` accepts a filter that matches a part of the test name, so a large
test suite does not need to run in full:

```sh
actus test persistence
actus test --module app::runtime
actus test --file app/runtime/tests/cursor.act
actus test persistence --module app::runtime --exact
actus test --list
```

The positional filter, `--module`, and `--file` are substring filters by
default. Add `--exact` when the value must match exactly. `--list` discovers
and prints the selected canonical test identities without executing them.

`--file` matches the path of a test file from the project root. A file or
directory of the project may also be written with `./` or as an absolute path.
A `--file` value that selects no test file stops the run before anything is
built, with exit status 2 and a message that names the value and says why:

```text
error: `--file tests/nosuch.act` selects no test: `tests/nosuch.act` does not exist
```

The other reasons are that the path is outside the project, or that it is a
file of the project that is not a test file (test files are the `.act` files
of `tests/` and of the `tests` directory of a module).

## Test build profiles

Without an option `actus test` builds with the manifest's `[build] profile`,
`debug` when it names none. It accepts the profile options of `actus build`,
with the same meaning and the same errors:

```sh
actus test --release
actus test --profile size
```

`--release` selects the `release` profile and `--profile <name>` selects
`debug`, `release` or `size`; a `[profile.<name>]` table in `Actus.toml`
overrides the optimization level of that profile. The two options are
exclusive, and an unknown profile is an error. The profile applies to every
test executable of the run on both back ends, so a heavy test runs at the
optimization level the project ships with and a CI job can check that tests
pass at `O0` and at `O3`. It changes how a test is optimized, never what it
means: runtime checks stay on and trap with the same report, and fault
injection, the per-test process, the empty working directory, the timeout, the
exit-status contract and `--strict` do not depend on the profile. The run
header names a profile other than `debug`:
`running 12 tests (release) (0 filtered)`. See ADR-0122.

Tests live in two places. A module's tests are the `.act` files of the `tests`
directory next to its facade (`src/app/runtime/tests/*.act` tests `app::runtime`);
they are compiled as part of the module and see its private declarations. The
project's tests are the `.act` files directly in `tests/`; they see only the
`open` declarations that facades export. A test is reported as
`<module path>::<verb>` or `tests::<verb>`, and `--module app::runtime` selects
the tests of one module. All files of one `tests` directory share one namespace,
so they can share helpers; a duplicate name is an error that names both files.

`actus build`, `actus run` and `actus check` ignore every `tests` directory,
and `actus fmt` formats them. A `meta test` verb in a production source file, a
`.act` file in a subdirectory of `tests/`, a `src/tests` directory, a
subdirectory of a `tests` directory, and a `tests/tests.act` facade are layout
errors (`E1143`, `E1144`) that name where the test belongs. See
[`meta test`](../meta-attributes/test.md).

Publication failure fixtures may declare one test-only fault, for example
`meta fault("flush_failure")`. These faults require a compiler built with the
`test-fault-injection` feature; the normal runtime archive does not contain the
fault symbol or control path. The fault is installed by the test runner for
one child process and is consumed once at the named native phase.
Fault metadata is for strict tests of failures only and is not an application
filesystem API. A normal compiler intentionally reports that a fault-bearing
test requires `--features test-fault-injection`; this is an expected build
boundary, not a test failure.

The currently supported fault names are fixed by the compiler and runtime; they
are not free-form labels:

- `staging_open_failure`: opening the staging file fails before any bytes are
  written;
- `write_failure`: the native write fails without reporting a partial count;
- `short_write`: the native write reports that fewer bytes were written;
- `flush_failure`: flushing the staged file fails;
- `close_failure`: closing the staged file fails after the write or flush;
- `cleanup_failure`: the pre-publication failure cleanup itself fails, so the
  root publication error and leftover staging state can be checked;
- `rename_failure`: publishing the staged file fails before replacement;
- `interrupted_before_rename`: the child terminates before the publication
  rename, so the old destination remains authoritative;
- `parent_open_failure`: opening the destination parent for synchronization
  fails after publication;
- `parent_sync_failure`: syncing the destination directory fails after the
  file publication step;
- `interrupted_publication`: the child terminates after the publication rename,
  so the fixture can verify post-rename crash-state recovery;
- `allocation_failure`: the next call of `box` gets no block, so the fixture can
  verify what its `Err` path releases.

For example, a test may select exactly one of these values:

```actus fragment
meta fault("short_write")
```

An unknown name, a duplicate `fault` declaration, or more than one fault on a
test is rejected during parsing or semantic test collection. Adding another
fault requires a compiler/runtime change and a corresponding strict fixture;
developers must not invent new names in test files.

For repository compiler work, also use the repository's Rust checks:

```sh
cargo fmt --all -- --check
cargo check --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
```

The repository config sets `RUST_TEST_THREADS` to `4`: the tests of one target
run in parallel, four at a time, locally and in CI. The number is bounded
because native integration fixtures start compiler and linker subprocesses,
which compete for the memory and the processors of the host. Set the variable to
a smaller number on a small machine:

```sh
RUST_TEST_THREADS=2 cargo test --all-targets --all-features
```

A test therefore shares nothing with the others of its process. It gives its
temporary files names of its own, from the process id and a counter, and a test
that sets an environment variable holds the lock that every test reading it
holds.

The backend can be selected for one build through the same validated
configuration path used by `Actus.toml`:

```sh
actus build --backend cranelift
actus build --backend llvm
actus run --backend cranelift
actus run --backend llvm
```

LLVM is the default backend of the standard Actus compiler build. Therefore
these commands use the same backend when no project manifest overrides
`build.backend`:

```sh
actus build --emit obj
actus build --backend llvm --emit obj
```

Use `build.backend = "cranelift"` in `Actus.toml`, or pass
`--backend cranelift`, when the project explicitly requires the compatibility
backend. The override is validated before emission. If the compiler binary
was built without the requested feature, the command fails and does not switch
to another backend. The same rule applies to `actus run`.

The selected backend must be enabled in the compiler build and compatible with
the selected target. The backend name is recorded in native artifact metadata,
so switching backends invalidates a stale artifact instead of reusing it.
That metadata also includes the target contract, profile, runtime, source-limit
policy, and runtime identity, so changing any of those inputs triggers the
same stale-artifact protection.

Record exact failures. Do not call a build successful when a later native link,
execution, target, or hardware step has not run.
