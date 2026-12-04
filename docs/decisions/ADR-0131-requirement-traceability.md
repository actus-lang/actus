# ADR-0131: Requirement Traceability

## Status

Accepted.

## Context

Actus is meant to be qualified as a tool for safety-critical software
(DO-330). Qualification asks for traceability in both directions: from each
requirement of the tool to the tests that verify it and the code that
implements it, and from each test and each rule-enforcing function back to a
requirement.

The requirements of the compiler are the normative rules of its ADRs. Until
now they had no names: a test or a function could refer to an ADR, but not to
one rule in it, and nothing showed which rules no test verified.

AGENTS.md states the working rules for identifiers and citations. This ADR
fixes their exact form, so that a program can read them, and defines the
checker that keeps them consistent.

## Decision

### 1. Identifiers

A requirement identifier has the form `REQ-<AREA>-<NNNN>`: the prefix `REQ`,
an area, and a number of exactly four decimal digits. The areas are the ones
AGENTS.md lists:

| Area | Rules about |
| --- | --- |
| `LEX` | tokens and the lexer |
| `PARSE` | the grammar and the parser |
| `TYPE` | types and type checking |
| `OWN` | moves and ownership roles |
| `VIEW` | views (`abs`, `ins`, `ref`) |
| `COPY` | copy types and `copy` |
| `CLEAN` | cleanup and release order |
| `EFF` | effects and budgets |
| `MOD` | modules, imports and facades |
| `DIAG` | diagnostics |
| `CLI` | the command line |
| `FMT` | the formatter |
| `STD` | the standard library |
| `FFI` | the C ABI and foreign verbs |
| `CG` | code generation |
| `PKG` | packages, lockfiles and registries |

A new area is added by changing this ADR and AGENTS.md together.

Numbers are assigned in order within an area, starting at `0001`. A number is
never reused and never renumbered, so the numbers of an area always run from
`0001` without a gap; a rule that is removed keeps its number as a retired
identifier (section 3).

A bug of the bug sheet is named `BUG-<NNNN>`, its sheet number with four
digits, such as `BUG-0143`. Bug identifiers are not defined in an ADR.

### 2. Where an identifier is defined

An identifier is defined once, in one ADR, by writing it in brackets at the
start of the paragraph or list item that states the rule, followed by a
space:

```text
[REQ-OWN-0001] An arena created by a verb is local to that verb: ...

- [REQ-OWN-0042] A struct literal given to an `erg` parameter moves into the
  callee.
```

The rule must be its own paragraph or list item, so that the defined text has
clear limits. A paragraph that states two rules is split. An identifier in
brackets anywhere else is an error.

An identifier written without brackets, in an ADR or elsewhere, is a reference
to the rule, not a definition. Text inside fenced code blocks and inline code
spans of an ADR is neither: it is ignored, so an ADR can show examples.

Only the normative rules of the compiler, its command line and its standard
library get identifiers: what a program, a diagnostic or generated code must
or must not do. Context, alternatives and consequences do not. The rules of
this ADR are rules for the repository, not requirements of the tool, and get
none.

An existing ADR gains identifiers when one of its rules is added or changed,
or in a traceability pass that covers it. A rule that a change does not touch
does not get an identifier invented for it.

### 3. Retired identifiers

A rule that is removed is retired, not deleted. Its definition stays in the
ADR, with the retirement in the brackets:

```text
[REQ-OWN-0042, retired by ADR-0140] A view of a field ...
[REQ-OWN-0043, retired by 3f2a9c1] ...
```

The retirement names the ADR that replaced the rule, or the commit that
removed it. A retired identifier may not be cited by a test or by code.

### 4. How a test cites a rule

The form of a citation depends on the language of the file: a Rust file cites
in doc comments, an Actus file in `"""` docstrings. Each form is valid only in
its own language.

In a Rust file, a test cites the rules it verifies with one line of its doc
comment (`///`) that holds only identifiers, separated by commas:

```rust
/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_returning_a_local_arena() { ... }
```

The citation line belongs to the doc comment directly above the test's
attributes. The doc comment may have other lines; the citation line holds
nothing but identifiers. A regression test of a bug names the bug, and the
rule the bug broke when there is one.

In an Actus file, a `meta test` verb cites rules only in its `"""` docstring,
on lines that start with `requirement:` or `bug:` and list identifiers
separated by commas:

```actus
"""Checks that a local arena cannot be returned.

requirement: REQ-OWN-0001
bug: BUG-0143
"""
meta test
verb local_arena_stays_in_its_verb() -> Int { ... }
```

A `requirement:` line in the doc comment of a Rust test, or a line of bare
identifiers in the docstring of an Actus test, is not a test citation and is
reported.

A test that does not run does not verify a rule: its citations are reported,
but they do not count as coverage. In Rust that is a test marked `#[ignore]`.
Actus has no way to skip a `meta test` today; if one is added, a test it skips
is treated the same way. A test limited to a platform, by `#[cfg(...)]` in
Rust or `meta target("...")` in Actus, runs on that platform and counts.

### 5. How code cites a rule

The function, type or module that checks or implements a rule names the
identifier in its documentation, anywhere in the text:

- in a Rust file, in a doc comment, `///` or `//!`;
- in an Actus file, only in a `"""` docstring.

```rust
/// REQ-OWN-0001: rejects returning an arena that this verb created.
```

```actus
"""Releases the arena of a holder in one step (REQ-CLEAN-0042)."""
```

A rule enforced in several places is cited in each.

An identifier in a plain comment, `//` in Rust or `#` in Actus, is neither a
test citation nor a code citation and is reported, because it is most often a
citation written in the wrong form.

### 6. The checker

The checker is the Rust test `tests/traceability.rs`. It is registered with
`harness = false` and has its own `main`, so it runs with every `cargo test`
on every platform CI uses and can also print a report. The pre-commit hook
(`.githooks/pre-commit`) runs it too, so a commit that breaks the trace is
stopped before it reaches CI. It reads:

- the ADRs, every `ADR-*.md` under `docs/decisions/`, for definitions and
  references;
- the Rust sources in `src/` and `tests/`, for test and code citations;
- the Actus sources in `library/std/`, for `meta test` and code citations;
- the list of rules without a test, `docs/roadmap/untested-requirements.md`
  (section 7).

The checker fails, with the file and line of each problem, when:

1. an identifier, a citation line or a retirement is malformed, or names an
   unknown area;
2. an identifier is defined twice, or a number of an area is missing;
3. a test or code cites an identifier that is not defined, or one that is
   retired, or an ADR refers to an identifier that is not defined;
4. a defined, not retired identifier has no test citing it and is not on the
   list of rules without a test;
5. an entry of that list is malformed or has no reason, or names an
   identifier that is not defined, is retired or has a test citing it;
6. an identifier appears in a plain comment, `//` in a Rust file or `#` in an
   Actus file, or a test citation has the form of the other language;
7. the list of rules without a test has an entry, and the version of the
   `actus` package is 1.0.0 or later (section 7).

It does not judge whether a test verifies the rule it cites, or whether every
rule has code citing it; review does that. Identifiers without a code citation
are counted in the report.

Strictness grows with the identifiers: the checker checks the identifiers that
exist, and an ADR without identifiers is not an error. The report counts such
ADRs, so the remaining traceability work stays visible.

The checker prints a human report by default: the number of ADRs with and
without identifiers, of identifiers defined, retired, covered by a test, on
the list without a test and without a code citation, then one line
`path:line: message` per problem. It exits with 1 when there is a problem.

`cargo test --test traceability -- --format json` prints the same content as
one JSON document instead, for tools such as a future audit through
`actus mcp`:

```json
{
  "schema_version": 1,
  "requirements": {
    "REQ-OWN-0001": {
      "adr": "docs/decisions/ADR-0030-lexical-scoped-arenas.md",
      "line": 62,
      "retired_by": null,
      "untested": false,
      "tests": [{ "path": "tests/semantic/local_arenas.rs", "line": 41,
                  "name": "rejects_returning_a_local_arena", "skipped": false }],
      "code": [{ "path": "src/semantic/ownership/local_arenas.rs", "line": 39 }]
    }
  },
  "adrs_without_requirements": ["docs/decisions/ADR-0001-..."],
  "violations": [{ "path": "...", "line": 3, "message": "..." }]
}
```

`skipped` is true for a test that does not run (section 4). Paths use `/` on
every platform, and keys and lists are sorted, so the output is deterministic.
Arguments the checker does not know, such as the `--test-threads` that
`cargo test` passes to every test binary, are ignored.

### 7. Rules without a test

A rule without a test is not done. A traceability pass over an existing ADR
can still find rules that no test verifies; the pass names them, and writing
their tests is separate work that the owner approves.

Such rules are listed in `docs/roadmap/untested-requirements.md`, one list
item per rule: the identifier, a dash, and on the same line the reason the
rule has no test yet, such as what the test needs that does not exist:

```text
- REQ-OWN-0044 — no test rejects a view stored into a field of an `ins` holder.
```

The list only shrinks: a rule on it whose test arrives must leave it in the
same change (check 5), and a new rule cannot be added to it to avoid writing
its test, because a change that adds a rule must add its test (AGENTS.md).

The list must be empty before Actus 1.0. The checker enforces it: when the
version of the `actus` package in `Cargo.toml` is 1.0.0 or later, an entry on
the list is a problem like a rule without a test (check 7).

## Consequences

- Each requirement has a stable name that a test, a function, a review and a
  qualification document can use.
- CI fails when a citation names a rule that does not exist or no longer
  applies, and when a rule loses its last test.
- The list of rules without a test and the report give the open
  traceability work in numbers, and the list is empty before Actus 1.0.
- Identifiers grow with the ADRs that change and with dedicated passes; the
  first pass covers the ownership core.

## Alternatives Considered

### Identifiers in a separate requirements document

Rejected. The rule and its rationale already live in the ADR; a second
document would restate them and drift from them.

### A checker in the compiler or in a script

Rejected for now. A Rust test runs in CI on every platform without a new
tool, and its report is what an `actus mcp` audit would read. The checker can
move into the compiler when that audit is built.

### Fail on every rule without a test at once

Rejected. The existing ADRs have rules that no single test names yet; failing
on each would block the passes that find them. The list of section 7 keeps
them visible and can only shrink.
