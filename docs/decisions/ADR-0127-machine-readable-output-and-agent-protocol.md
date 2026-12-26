# ADR-0127: Machine-Readable Output and the Agent Protocol

## Status

Accepted.

## Context

A coding agent that writes Actus learns the language from text written outside
the compiler: a guide, a website, an earlier conversation. That text drifts.
The website still described Actus 0.1.5 rules after 0.2.0 changed how scalars,
structs and `case` behave, and every example had to be run again to find out.
The compiler is the only source that cannot be out of date, but an agent can
reach it only by running a command and reading text meant for a person.

The compiler already holds most of what an agent needs:

- Every diagnostic is a value independent of terminal rendering, with a stable
  `E####` code, a phase, a severity, a span, related locations and an optional
  suggestion (`src/diagnostics/model.rs`). Diagnostics are sorted
  deterministically.
- `src/diagnostics/renderer/json.rs` serializes diagnostics as JSON, but no
  command uses it. Its spans are byte offsets only, and a suggestion is free
  text, not an edit a tool can apply.
- `actus check` reports from several places (configuration, parsing, module
  resolution, strict conformance), each writing to standard error directly.
- `actus version --json` prints the toolchain identity with snake_case keys.
  The CI and the release verification script read it.
- The language server already answers `actus/semanticModel` and
  `actus/memoryGraph`: types and the ownership state of bindings (owned,
  moved, frozen, borrowed) for an open document.
- [ADR-0123](ADR-0123-diagnostic-code-catalog.md) accepted `actus explain
  E####` and a catalog embedded in the binary. Neither is implemented yet.

## Decision

### One body of knowledge, several renderers

What the compiler knows is computed once, by the compiler pipeline, and shown
in several forms: terminal text, LSP messages, JSON, and later the agent
protocol. A form never computes knowledge of its own. A capability offered to
an agent is first a capability of the command line or the language server, so
a person can use it too. Nothing exists only for agents.

### `--format`

Commands that report results take `--format <name>`. The default is `human`,
the current text. This change adds `json`. The names `sarif`, `github` and
`junit` are reserved for later; until they exist, an unknown name is a usage
error (exit status 2) that lists the accepted names.

- `actus version --format json` (and `actus --version --format json`) replaces
  `--json`, which is removed. Actus has no users who depend on it yet. The
  identity document keeps its fields and `schema_version: 1`.
- `actus check --format json` is the first diagnostic command with JSON
  output. `build`, `test` and `fmt --check` follow with the same document
  shape when they need it.

A repeated `--format` is a usage error.

### The `check` document

With `--format json`, `actus check` writes exactly one JSON document to
standard output and nothing to standard error, whether the check passes or
fails. The exit status does not change: 0 when the check passes, 1 when it
reports an error, 2 for a usage error. A usage error is found before the
format is known to apply and stays plain text on standard error.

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
      "related": []
    }
  ]
}
```

- Every key is snake_case, like the identity document. The keys `sourcePath`
  and `relatedInformation` of the current renderer become `source_path` and
  `related`. The language server keeps the camelCase of the LSP
  specification; that is its protocol, not this contract.
- `span` holds byte offsets into the file named by `source_path`. `start` and
  `end` hold the 1-based line and the 1-based column counted in characters,
  the same numbers the terminal output prints after `at`.
- A diagnostic about a whole file has `null` for `span`, `start` and `end`.
- Diagnostics appear in the order the terminal prints them, warnings
  included, so the two forms never disagree. The terminal hint line about
  `actus explain` is not part of the document. The order of the keys in an
  object carries no meaning.
- Every failure that `check` can report is a `Diagnostic` with a catalog code.
  A failure that is plain text today, such as an unreadable input file, gets
  a code in the catalog when it moves into the document.
- `success` is `true` exactly when the exit status is 0.

`check` collects its findings through one diagnostic sink with a terminal
form and a JSON form, instead of writing to standard error from each stage.
The terminal output of `actus check` stays byte for byte the same.

A field may be added to the document without a new `schema_version`; a field
is never removed or renamed without one.

### Fixes

A later change adds `fixes` to each diagnostic. Each fix is one way to
correct the program; when a diagnostic has two fixes, they are alternatives.
A fix has a short `title`, an `applicability` and a list of edits, each a
`source_path`, a `span` and the replacement text. An insertion has an empty
span, a deletion an empty replacement.

The `applicability` is one of two values:

- `safe`: applying the fix cannot change what the program means, such as
  inserting a missing `;` or renaming a misspelled parameter, field or
  variant to the only name that fits. A tool or an agent may apply it
  without asking.
- `review`: the fix changes behaviour or removes code, such as changing the
  role of an argument (`dat` transfers ownership) or deleting an arm that can
  never match. A person or an agent looks at it before it is applied.

Tools apply only `safe` fixes automatically. A fix whose effect the compiler
cannot judge is `review`.

The edits of one fix follow three rules, so a tool can apply them without
recomputing offsets:

- Every span is a byte range of the source as the diagnostic saw it, before
  any edit of the fix is applied.
- No two edits of one fix in the same file overlap, and two insertions never
  share a position.
- The edits are sorted by `source_path` and then by span start. A tool that
  applies them one at a time applies them from the last to the first, so an
  earlier edit never moves the offsets of a later one.

Applying a fix changes the source, so the spans of every other diagnostic and
fix are stale afterwards; the tool runs `check` again. The free-text
`suggestion` stays. The same edits become LSP code actions, so the person in
an editor gets the fix the agent gets.

### Unsaved source

An agent checks code before it writes it to disk, and the server must not
create temporary files to do so. The compilation session therefore accepts
overlays: a path and the text that replaces that file's contents for one
check. Module resolution, diagnostics and spans use the overlay as if it were
the file, and the file on disk is not read or written. The language server
already keeps open documents in memory; overlays give the same ability to
the whole project check.

The command line reaches overlays through `actus check --stdin-path <path>`:
the text of `<path>` is read from standard input, and `<path>` names the file
in diagnostics and decides its module. The server passes overlays in memory,
without standard input.

### `actus mcp`

After the JSON contract exists, the same binary gains `actus mcp`, a Model
Context Protocol server on standard input and output. It needs no separate
installation. It reads and checks; it never writes a file, and it runs no
program in its first version. Its first tools are:

- **check**: the `check` document for a project, with unsaved files as
  overlays;
- **explain**: the catalog entry of an `E####` code, from the catalog
  embedded in the binary (the ADR-0123 part that is not implemented yet is
  implemented first, as `actus explain`);
- **binding state**: the type and ownership state of a binding at a line, from
  the analysis behind `actus/memoryGraph`;
- **signature**: the signature, roles and documentation block of a verb,
  from the project or the standard library.

The server reports the compiler version and edition, so an agent knows which
rules apply. More tools are added when the use of these shows they are
needed. The server uses the same analysis as `actus check` and the language
server and has no logic of its own.

The server reads only below its root. An agent asks about the project that
the person works on, and the editor that starts the server knows that project
as its workspace folder, but not every editor can set the working directory of
the server it starts (Cursor has no such setting). Both VS Code and Cursor
expand `${workspaceFolder}` in the arguments, so the root can be given there.
The confinement of the tools to the root is unchanged.

- [REQ-CLI-0024] `actus mcp [--root <dir>]`: the root of the server is `<dir>`
  when `--root` is given, and the directory the server is started in otherwise.
  `<dir>` names a directory that exists; a relative `<dir>` is relative to the
  directory the server is started in. `--root` is given at most once and needs
  a value, and the command takes no other argument. Each refusal is an error
  on standard error with exit status 2, before anything is served.

The protocol code lives in `src/mcp/`, a module beside `src/lsp/`: message
framing, the tool descriptions and the request handlers. `src/cli/mcp.rs` only
starts the server, as `src/cli/lsp.rs` starts the language server.

`src/mcp/` does not use the internals of `src/lsp/`. The analysis behind
`actus/semanticModel` and `actus/memoryGraph` lives in `src/lsp/queries/`
today. Before the server uses it, it moves to the queries of the compilation
session (`src/session/`), and both servers call it there. Protocol plumbing
that both servers need, such as standard-input framing, moves to a shared
module the same way, and only when both actually use it.

### Not part of this decision

Typed holes, a placeholder that `check` answers with the expected type, role
and visible bindings, are a language feature, not part of the protocol. They
need their own ADR once `actus mcp` works.

## Order

1. This ADR.
2. `actus version --format json`, replacing `--json`.
3. One diagnostic sink in `check`, with no change to its terminal output.
4. `actus check --format json`.
5. Overlays in the compilation session and `actus check --stdin-path`.
6. `actus explain` and the embedded catalog (ADR-0123).
7. Structured fixes.
8. The binding-state and semantic-model analysis moves from `src/lsp/` to the
   session queries, with no change to the language server's responses.
9. `actus mcp` in `src/mcp/` with the four tools.

## Consequences

- Agents, CI jobs and editors read one contract that comes from the compiler
  itself and cannot fall behind it.
- `check` gains a sink abstraction, and every stage reports through it.
- Scripts that ran `actus --version --json` must use `--format json`. The CI
  workflow and the release verification script change in the same commit.
- The MCP server stays thin; a missing capability is added to the compiler
  first.
- `src/mcp/` and `src/lsp/` depend on the shared session queries and never on
  each other.

## Alternatives Considered

### Build the MCP server first

Rejected. The knowledge would be shaped for one protocol and locked inside it.
JSON output serves CI, editors and scripts on its own, and the server becomes
a thin layer over it.

### Keep `--json`

Rejected. A boolean flag cannot grow to SARIF, GitHub annotations or JUnit,
and two spellings for one choice would remain forever.

### A separate agent binary or package

Rejected. It would need its own installation and could fall out of step with
the compiler it describes.

### Let the server edit files and run programs

Rejected for the first version. A server that only reads cannot damage a
project; the agent applies edits through its own tools, where the person sees
them.

## 2026-12-04: the language server runs the analysis of `check`

The language server analyzed the module of an open document through its own
route, and `actus/semanticModel` analyzed the document alone. The same program
then had two answers: the hierarchical scope validation (ADR-0110) ran in
`actus check` and not in the editor (E1119 in one, E1069 in the other), a
qualified constant of another module passed as an `abs` scalar argument was
rejected with E1016 in the editor and accepted by `check`, and a file of a
package that imports other modules had no semantic model at all (BUG-0181,
BUG-0180).

No language rule changes: no participant, role or state is added or removed,
and the program accepted is the one `check` accepts. The server stops having
its own opinion of a package.

- [REQ-DIAG-0014] For an open document that is part of a package, the language
  server reports the diagnostics `actus check <file>` reports for that file: it
  builds the same module plan and runs the same validation of the plan inside
  one compilation session whose files are the open documents. The codes,
  messages and spans are those of `check`. A finding in the document is placed
  on the document; a finding in another file is placed on that file, and the
  document gets the error at the import declaration through which the file is
  reached (BUG-0175). Every analysis of an open document publishes the list of
  that document, empty when it has no diagnostic.
  A manifest or lockfile that does not load is placed on that file and the
  document gets no follow-on error (REQ-DIAG-0016, ADR-0141).
- [REQ-DIAG-0015] `actus/semanticModel` and `actus/memoryGraph` of a document
  of a package answer from the facts of that same analysis, split to the
  document's file with the code the MCP tools use, so a package file that
  checks has `state: "available"` with the bindings, history, cleanup, views
  and loans of that file only, with ranges in the document's own text. A
  package that does not check answers `state: "invalid"` with a `reason` that
  names the first failure (its code and message).
- [REQ-DIAG-0035] The `type` of a literal in `actus/semanticModel` is the type
  of the value that the literal hands over, which the record of the analysis
  names (REQ-CG-0050): a literal without a suffix takes the type of the place
  that receives it, so the `1.5` of `erg x: f32 = 1.5;` is an `f32` and the `7`
  of `erg n: u8 = 7;` a `u8`. It is no type worked out from how the literal is
  written.
- The analysis is kept per document for one state of the workspace (any open,
  change or close of a document changes the state), so the diagnostics and the
  two queries of one document version share one analysis. A document outside a
  package keeps the analysis of the document alone.

## 2026-12-06: the editor names a declaration by its identity

No language rule changes. Two modules of one package may declare a verb or a type
of one name (ADR-0141), so the language server no longer finds a declaration by
its spelling. It resolves a use through the same analysis as REQ-DIAG-0014 and
names the declaration it stands for (REQ-DIAG-0018); a name that several opened
modules offer shows every candidate (REQ-DIAG-0019) and a declaration with a twin
is shown with its module (REQ-DIAG-0020). Signature help and member completion
follow the module a name is written after (REQ-DIAG-0021, REQ-DIAG-0022), and a
configuration failure is published on its file (REQ-DIAG-0016, REQ-DIAG-0017).
The MCP tools already answered by identity and are unchanged.

## 2026-12-09: `actus test` prints a diagnostic as `check` prints it

No language rule changes. When a test file did not check, `actus test` put
`error:` in front of the rendered diagnostic, so the line read
`error: ./tests/x.act: error[E1069] at 3:31: unknown verb ...`, and a module
whose test files did not load added `cannot load module <path>:` as well
(BUG-0185). The diagnostic already names its file, its code and its position;
the text in front of it only repeated that an error happened.

- [REQ-CLI-0031] When `actus test` stops before it runs a test because a file
  does not check (it does not parse, its module or test directory does not
  load, its test layout is wrong, or it fails analysis), it prints each
  diagnostic once, in the form `actus check` prints it for the same path:
  `<path>: error[<code>] at <line>:<column>: <message>`, with nothing in front.
  A failure that is not a diagnostic keeps the form `error: <message>`. The
  closing `actus explain` hint and the exit status 1 are unchanged.
  `actus test` has no `--format json`, so there is no JSON form to keep in
  step.

## 2026-12-09: a `--file` of `actus test` that selects nothing is an error

No language rule changes. `actus test --file <path>` with a path that does not
exist, or that is not a test file of the project, selected no test and still
reported `test result: ok. 0 passed`, so a mistyped path looked like a passing
run (BUG-0186). `--file` stays a substring filter on the path of a test file
from the project root (ADR-0121).

- [REQ-CLI-0032] `actus test --file <path>` selects at least one test file of
  the project, or the command stops before it builds anything, prints
  `` error: `--file <path>` selects no test: <reason> `` on standard error and
  exits with status 2, as for any other argument that is refused
  (REQ-CLI-0024). The reason is that `<path>` does not exist, that it is
  outside the project, or that it is not a test file of the project. A
  `<path>` that exists inside the project, written from the project root, with
  `./` or as an absolute path, is matched as its path from the project root,
  so all three spellings select the same test file. The positional filter and
  `--module` still select from the test files that `--file` selects, and may
  leave no test.

## 2026-12-09: `actus new` and `actus init` take their options in any order

No language rule changes. `actus new --lib geo` was refused as an unknown
option while `actus new geo --lib` worked (BUG-0188). The parser was fixed
with the library packages of 0.4.0 (ADR-0140) without a rule; this note gives
it one.

- [REQ-CLI-0033] `actus new <name>` takes its options (`--lib`,
  `--runtime <profile>`, `--vcs <kind>`, `--no-git`) before or after `<name>`,
  and an option with a value keeps its value next to it; `actus init` takes the
  same options in any order and no name. An unknown option, a second name (a
  name for `init`) or a missing name for `new` is an error on standard error
  with exit status 2, and no project is created.
