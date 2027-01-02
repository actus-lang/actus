# Actus Engineering Rules

The human-facing language and compiler handbook is [docs/guide/README.md](docs/guide/README.md). Use the agent-reference section for the short operational workflow.

This document defines the mandatory engineering rules for the Actus repository. These rules exist to keep the compiler modular, reviewable, testable, and predictable as the project grows.

## 1. Architectural Principles

Actus must be developed as a modular compiler, not as a collection of unrelated implementation details.

Every module must have one clear responsibility. Unrelated functionality must be split into separate modules before implementation grows large.

The compiler pipeline is strictly one-directional:

```text
lexer -> parser -> ast -> semantic -> mira -> codegen
```

Dependencies may move forward through this pipeline only. Reverse dependencies are strictly forbidden.

The following boundaries are mandatory:

- The lexer must not contain parser or semantic logic.
- The parser must not perform ownership or borrow checking.
- AST types must not depend on C99 code-generation details.
- The semantic analyzer must not print directly to the terminal.
- MIRA (`src/mira`) is made from a checked program only. It decides what happens in
  which order, and names no back end.
- The code generator makes functions from MIRA bodies. It must not infer or repair
  semantic correctness, and it derives no release of its own.
- Diagnostics must be represented independently from terminal rendering.
- Backend-specific types must not leak into frontend modules.

## 2. Required Source Structure

The source tree should follow this structure as the compiler grows:

```text
src/
├── lib.rs
├── main.rs
├── bin/
├── lexer/
├── parser/
├── ast/
├── semantic/
├── mira/
├── codegen/
├── diagnostics/
├── modules/
├── scratch/
├── session/
│   ├── compilation.rs
│   ├── file_access.rs
│   ├── overlays.rs
│   ├── parsed.rs
│   ├── queries.rs
│   └── source_map.rs
├── configuration/
├── conformance/
├── packages/
│   ├── identity/
│   ├── interface/
│   ├── registry/
│   ├── archive.rs
│   └── integrity.rs
├── project/
│   ├── check/
│   ├── fix/
│   ├── publication/
│   └── artifact_metadata.rs
├── cli/
├── lsp/
├── mcp/
├── formatter/
├── target/
├── runtime/
└── ffi/
```

This structure is a guide for the initial implementation and may grow with new, clearly justified modules.

Module files such as `mod.rs` should define module boundaries and public exports. Substantial implementation logic belongs in responsibility-specific files.

Do not create a new file, action, or helper for logic under ~30 lines that is
used in one place. Keep it inline where it is used. A new file requires real
size, multiple callers, or an independent test suite.

The following generic filenames are forbidden:

- `utils.rs`
- `helpers.rs`
- `misc.rs`
- `common.rs`, unless the module has a precise, documented architectural role

Files must be named after their primary responsibility.

## Source layout

The source-layout contract is defined by
[ADR-0106](docs/decisions/ADR-0106-source-layout-and-module-facades.md).

- A directory is a module and `mod.rs` is a facade containing declarations,
  attributes, documentation, and imports/re-exports only.
- `X.rs` and `X/` must not coexist; a submodule requires at least two related
  files, and a one-file directory is not created.
- Do not use generic names (`utils`, `common`, `helpers`, `misc`, `support`,
  `implementation`, `entry`, `core`, `base`, `impl`, or `stuff`), parent-name
  duplicates, or Rust keywords as source filenames.
- Private source unit tests belong in the owning module's `tests.rs`; mirrored
  integration tests belong in `tests/`. When one `tests.rs` would pass the
  file size cap, further test files named `<subject>_tests.rs` sit beside it.
- A module has one path: when a module moves, `use` lines in `src` and `tests`
  are rewritten and no alias for the old path is kept.
- Only module directories, `lib.rs`, `main.rs` and `bin/` sit at the top of
  `src`.
- Siblings that share a first word (the text before the first underscore, a
  final `s` ignored) form one module: two directories, a file beside a
  directory, or three or more files. A pair of files is grouped when imports
  show one family in a directory that holds other families.
- Layout-only changes must preserve logic, ABI, diagnostics, snapshots, and
  CLI output.

## 3. File Size Limits

File size limits are architectural guardrails and must be treated as mandatory review rules.

The limits measure **code-bearing lines**, not raw physical lines. Blank lines,
Rust-style `//` and `/* ... */` comments, and Actus `#` comments are ignored.
Inline comments do not add a line when code is already present on that line.
Actus triple-quoted `""" ... """` documentation blocks, single-line or
multi-line, are documentation and are not counted either, so complete
docstrings are never penalized; code on the same line as a closing `"""` still
counts. The diagnostic reports the measured code-line count explicitly.

- Preferred size: 500 lines or fewer.
- Warning threshold: 600 lines.
- Hard limit: 800 lines.

A file must not exceed 800 lines without an explicit architectural exception documented in the pull request. The exception must explain why splitting the file would damage cohesion and identify a future decomposition path if one exists.

Generated files, fixture data, and intentionally tabular test data may be exempt when they are clearly marked and excluded from ordinary source modules.

## 4. Function Size Limits

- Preferred size: 30 lines or fewer.
- Warning threshold: 40 lines.
- Hard limit: 60 lines.

A function must not exceed 60 lines without an explicit architectural exception documented in the pull request.

Each function must have one clear responsibility. Large conditionals, repeated conversion logic, and independent validation stages must be extracted into named functions or dedicated modules.

A large `match` expression may be acceptable when each branch is short, cohesive, and part of one operation. It must not be used to hide multiple unrelated responsibilities.

## 5. Types and Data Structures

- Each major domain type should have one primary source file.
- AST type families should be separated by responsibility.
- Semantic state types must not be mixed with parser-only types.
- Backend types must not be introduced into the AST or lexer.
- Large `impl` blocks must be split by responsibility where practical.
- State transitions must be represented explicitly rather than encoded through undocumented flags.
- Ownership and borrow state must remain distinguishable from syntax state.

## 6. Naming Rules

- Types and traits use `PascalCase`.
- Functions, methods, variables, and modules use `snake_case`.
- Enum variants use `PascalCase`.
- Constants use `SCREAMING_SNAKE_CASE`.
- Diagnostic codes use stable `E####` identifiers.
- Names must describe domain meaning rather than implementation convenience.
- Abbreviations are forbidden unless they are established language or domain terms.
- Generic names such as `data`, `thing`, `item`, and `value` should be replaced with precise names when the context does not make the meaning obvious.

## 7. Visibility and Public API

- Use `pub` only when a symbol is part of an intentional module API.
- Keep implementation details private.
- Use `pub use` only to provide a deliberate facade.
- Every new public type, function, trait, or constant must have a clear reason to be public.
- Public API changes must include tests and documentation updates where applicable.
- Circular dependencies must be solved by changing the abstraction boundary, not by adding shortcuts.

## 8. Testing Rules

Tests must be organized by the same conceptual boundaries as production code:

```text
tests/
├── lexer/
├── parser/
├── diagnostics/
├── semantic/
├── cleanup/
└── codegen/
```

Every new module must include relevant tests. Every bug fix must include a regression test unless the change is strictly documentation or build configuration.

Tests should verify one rule or behavior at a time. Large all-in-one tests are discouraged because they make failures difficult to diagnose.

The compiler must test both accepted and rejected programs. Negative tests are essential for ownership, borrowing, syntax, diagnostics, and cleanup behavior.

Tests should cover, where applicable:

- valid and invalid tokens;
- parser acceptance and rejection;
- source spans;
- stable diagnostics;
- ownership transitions;
- borrow records and frozen owners;
- use-after-move and use-after-drop;
- non-escaping borrow rules;
- deterministic LIFO cleanup;
- early return, `break`, and `continue` unwinding;
- generated C output.

## 9. Change and Commit Rules

- One commit must represent one logical change.
- Unrelated refactoring must not be mixed into feature or bug-fix commits.
- New behavior must include or update tests.
- Public API changes must include documentation updates.
- A file exceeding the hard size limit must not be introduced without documented approval.
- Commit messages must follow the Conventional Commits format:

```text
type(scope): description
```

Allowed types are:

```text
feat, fix, docs, style, refactor, perf, test, build, ci, chore, revert
```

Commit descriptions must be specific, concise, and written in the imperative mood where practical.

## 10. Required Quality Checks

Before a change is considered complete, the following checks must pass:

```sh
cargo fmt --all -- --check
cargo check --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
```

Additional checks may be required for parser, semantic analyzer, generated code, fuzzing, or release changes.

The CI system must enforce the same checks as local development. Local hooks are useful for fast feedback, but CI is the final authority.

## 11. Documentation and Decisions

Major architectural decisions must be documented before or alongside implementation. This includes changes to:

- ownership or borrow semantics;
- compiler phase boundaries;
- AST representation;
- diagnostic behavior;
- generated-code contracts;
- public command-line interfaces;
- repository or release policy.

Architecture decision records should be stored under:

```text
docs/decisions/
```

The README, manifesto, roadmap, and implementation must not contradict one another. When behavior changes, all affected documentation must be updated in the same logical change.

### The ergative model is the reference for language decisions

Actus is not Rust with other keywords. It is built on the ergative model of
Georgian grammar: a `verb` is an action, every value that takes part in it is a
participant with a role, the verb's signature declares each role, and the call
site writes the role again (`f(x: dat b)`), the way a case ending marks a noun
in a sentence. The four roles are `erg` (the owner that acts), `abs` (what is
only observed and stays unchanged), `ins` (the instrument, lent for the call
and returned) and `dat` (what is handed over). The model is described in
[docs/manuscript/en/01-foundations-and-mental-model.md](docs/manuscript/en/01-foundations-and-mental-model.md).

- **A language decision is argued from the model first.** An ADR, a new rule,
  a rejection, a relaxation or a diagnostic answers: who takes part in the
  action, in which role, what the verb does to each participant, and in which
  state (active, moved, frozen, suspended) each one is before and after. The
  ADR writes this argument down.
- **Other languages are a comparison, never the reason.** "Rust does this" or
  "Rust rejects this" alone does not justify accepting or rejecting anything.
  When Rust, C or Zig and the role model disagree, the model decides and the
  ADR names the difference.
- **Roles belong to the participant, not to the type.** Ownership and access
  are written as roles at the place a value takes part in an action. Do not add
  reference types, lifetime parameters, `&`/`&mut`-like type constructors or
  borrow annotations on types. A new way of taking part in an action is a role
  decision with its own ADR, never a type-level workaround.
- **New features speak the role vocabulary.** Copies (`copy(value: abs x)`),
  C contracts, diagnostics, `actus explain`, MCP output and documentation
  describe participants by role and state, and do not explain Actus through
  Rust syntax or Rust terms.
- **Scalars are values (ADR-0126) and carry no role.** This is part of the
  model, not an exception to it: a number is a value, not a participant.
- **Report drift before building it.** A change that would make Actus code
  read less like an action with role-marked participants and more like another
  language is reported to the maintainer before it is implemented.

### Requirement identifiers and traceability

Actus is built to be qualified as a tool for safety-critical software
(DO-330). Qualification needs traceability in both directions: from every
requirement to the tests that verify it and the code that implements it, and
from every test and every piece of rule-enforcing code back to a requirement.
The rules below build that trace while the compiler is still small.

- **Every normative rule has an identifier.** When an ADR is written or its
  decision changes, each rule it adds or changes gets a stable identifier of
  the form `REQ-<AREA>-<NNNN>`, written in brackets at the start of the
  sentence or list item that states the rule, for example
  `[REQ-OWN-0042] A view ends with the scope of the binding that holds it.`
  Areas: `LEX`, `PARSE`, `TYPE`, `OWN` (moves and roles), `VIEW`, `COPY`,
  `CLEAN` (cleanup), `EFF` (effects and budgets), `MOD` (modules), `DIAG`,
  `CLI`, `FMT`, `STD`, `FFI`, `CG` (code generation), `PKG` (packages,
  lockfiles and registries). Numbers are assigned in
  order within an area and are never reused or renumbered.
- **A removed rule is retired, not deleted.** Its identifier stays in the ADR,
  marked retired with the ADR or commit that retired it, like retired
  diagnostic codes.
- **Tests cite the rules they verify.** A Rust test that verifies a rule names
  its identifier in a doc comment directly above the test (`/// REQ-OWN-0042`;
  several identifiers on one line, separated by commas). An Actus `meta test`
  verb names it in its docstring on a line `requirement: REQ-OWN-0042`. A
  regression test of a bug also names the bug (`BUG-0143`) and, when the bug
  broke a rule, that rule's identifier.
- **Code cites the rules it enforces.** The function that checks or implements
  a rule names the identifier in its doc comment. A rule enforced in several
  places is cited in each.
- **A rule without a test is not done.** A change that adds or changes a rule
  is complete only when at least one test cites the rule and was seen failing
  once. Removing the last test that cites an identifier is a change to an
  existing test and needs the owner's approval.
- **Existing ADRs gain identifiers when they change.** Do not invent
  identifiers for rules a change does not touch; a dedicated traceability
  pass will cover the rest.
- **Source-layout rules have no identifiers.** The rules of ADR-0106 are rules
  for the repository, not requirements on the compiler; the architecture
  conformance test enforces them.
- **Reporting.** The traceability checker `tests/traceability.rs` (ADR-0131)
  runs with `cargo test` and reports rules without tests, tests and code
  citing unknown identifiers, and retired identifiers still cited.
  `cargo test --offline --test traceability -- --format json` prints the JSON
  report. The report of every change still lists the identifiers it added,
  changed or retired and the tests that cite each one.

## 12. Review Standard

A change is ready for review only when:

- its responsibility is clear;
- its module boundaries are correct;
- file and function limits are respected;
- tests cover the behavior and relevant failure cases;
- diagnostics are deterministic;
- the required quality checks pass;
- no unrelated files or refactors are included;
- documentation reflects the implemented behavior.

When a design appears to require a large file, a large function, a generic utility module, or a reverse dependency, stop and revisit the architecture before adding code.

## Actus Language & Standard Library Coding Standards

These rules apply specifically to Actus source files and the Actus standard
library.

### 1. Actus Module Facades and Modularity

- A directory module has one canonical facade file whose name matches the
  module directory. For example, `library/std/src/io/io.act` is the facade
  for the `io` module.
- The facade is the public gateway. It re-exports sibling declarations with
  extensionless `open` declarations such as `open stdin;` and `open stdout;`.
- Sibling `.act` files share the module's internal scope and may use one
  another's declarations without import boilerplate.
- Only declarations exposed through the facade are visible to external
  consumers.
- Sibling discovery and facade exports must be deterministic and duplicate
  declarations must be rejected at compile time.
- Actus source and standard-library modules must follow Actus facade and
  sibling rules; no unrelated language's module conventions belong here.

### 2. File Size and Proactive Modularity

- Actus source files and standard-library modules must remain below the
  repository's 800-line hard limit.
- At approximately 600 lines, decomposition must be planned before further
  feature growth.
- Decompose by domain responsibility: facade, error types, ownership-aware
  input, output bridges, and stream operations belong in separate sibling
  files when they are independently understandable.
- Do not create monolithic standard-library modules merely to avoid defining
  a clear facade boundary.

### 3. C ABI and Typed Error Boundaries

- C ABI bridges must use explicit, documented status contracts. Arithmetic
  encodings such as `status - 2` or `status - 1` are forbidden.
- A byte-oriented bridge returns a non-negative actual byte count on success,
  `-1` for failure, and `-2` for end-of-stream where that status applies.
- Actus public APIs must translate raw C statuses into `Result[T, E]` before
  exposing them to application code.
- Callers should use the `?` operator for compatible error propagation.
- Ownership roles must be checked before crossing the ABI boundary, and the
  bridge must not hide allocation, ownership transfer, or cleanup behavior.

### 4. Ownership Roles and Zero-Allocation I/O

- `erg` identifies the active owner and the binding permitted to mutate its
  resource.
- `abs` identifies a read-only, non-owning view; it does not consume or drop
  the source resource.
- `ins` identifies an exclusive call-scope loan. An `ins Buffer` may be filled
  in place and is restored to the caller after the call without a new buffer
  allocation.
- `dat` identifies a terminal ownership transfer to the callee.
- Streaming input should accept caller-provided `ins Buffer` storage so loops
  can reuse the same allocation and remain zero-allocation.
- Output operations should accept `abs Buffer` when they only inspect bytes.

### 5. Public Actus Documentation

- Every public Actus type, enum, external bridge, and verb must have a `"""`
  documentation block.
- Every verb, public or private, must have a `"""` documentation block: strict
  mode reports a private verb without one with `E1840`. Private verbs need a
  complete, informative description (purpose, inputs, outputs, errors and side
  effects as applicable), never a few words written to satisfy the check.
- Documentation must state the relevant ownership role, return value, error
  variants, side effects, and C ABI relationship where applicable.
- `Result.Ok(count)` must be documented as the exact number of processed
  bytes, not as a success flag or encoded status.
- Comments must describe implemented behavior and must not promise hidden
  runtime guarantees that the implementation does not provide.

### 6. Actus Quality Gates

Before committing Actus compiler or standard-library changes, run the required
repository checks and any relevant native or semantic integration tests:

```sh
cargo fmt --all -- --check
cargo check --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
scripts/check_source_limits.sh
git diff --check
```

Public API changes require documentation and tests. Ownership, borrowing, C
ABI, and standard-library changes require both accepted and rejected cases;
native runtime behavior must be verified with an execution test where the
change crosses the code-generation boundary.

### Verification rule

- Never present a test as passing unless it actually executed. A test that
  skipped (missing tool, early return, ignored) counts as NOT RUN, and the
  report must say so explicitly.
- Every new or changed test must be seen failing once: break the expected
  value or input deliberately, run it, confirm it fails, then restore.
- Before asking for a commit, list each new test with: ran / skipped, and the
  command used.
- GITHUB_ENV / GITHUB_PATH only affect later steps; inside the same step use
  `export`.
- Digests, SHAs, commit hashes and action pins are copied from an existing file
  or command output, never typed from memory.
- Workflow shell code must run on every runner it targets (macOS ships bash
  3.2: no mapfile, no associative arrays); prefer Python for logic.
