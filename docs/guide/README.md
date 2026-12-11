# Actus Handbook

This is the user handbook for the Actus programming language, compiler, and
standard library.

The handbook explains how to read and write Actus code, how ownership and
module boundaries work, how to use the standard library, and how to check,
test, format, and build a project.

## Choose a reading path

### First Actus program

1. [Language overview](language/overview.md)
2. [First program](language/first-program.md)
3. [Source files and project layout](language/source-files-and-layout.md)
4. [Types and literals](language/types-and-literals.md)
5. [Verbs and contracts](language/verbs-and-contracts.md)
6. [Expressions and statements](language/expressions-and-statements.md)
7. [Project setup](workflow/project-setup.md)
8. [Check, test, and build](workflow/check-test-and-build.md)

### Working with ownership

1. [Ownership overview](ownership/overview.md)
2. [Roles](ownership/roles.md)
3. [`erg`](ownership/erg.md)
4. [`abs`](ownership/abs.md)
5. [`dat`](ownership/dat.md)
6. [`ins`](ownership/ins.md)
7. [Moves and scalar reuse](ownership/moves-and-reuse.md)
8. [Cleanup and scope](ownership/cleanup-and-scope.md)
9. [Ownership diagnostics](ownership/common-diagnostics.md)

### Intermediate Actus work

1. [Ownership overview](ownership/overview.md)
2. [Structs and enums](language/structs.md)
3. [Arrays and buffers](language/arrays-and-buffers.md)
4. [Arenas](language/arenas.md)
5. [Modules and facades](modules/overview.md)
6. [Errors and results](library/errors/README.md)
7. [Debugging](workflow/debugging.md)

### Advanced Actus work

1. [Generics](language/generics.md)
2. [Packs](language/packs.md)
3. [Constants](language/constants.md)
4. [Regions](library/region/README.md)
5. [Boxes for large values](library/boxed/README.md)
6. [Native builds](compiler/native-builds.md)
7. [Backends and support matrix](compiler/backends-and-support.md)
8. [Wire](library/wire/README.md)
9. [Benchmarks](workflow/benchmarks.md)

### Building a project

1. [Project setup](workflow/project-setup.md)
2. [`Actus.toml`](compiler/actus-toml.md)
3. [Packages and the registry](workflow/packages.md)
4. [Lockfiles](compiler/lockfiles.md)
5. [Modules and facades](modules/overview.md)
6. [Runtime profiles](library/runtime-profiles.md)
7. [Targets and profiles](compiler/targets-and-profiles.md)
8. [Check, test, and build](workflow/check-test-and-build.md)
9. [Native builds](compiler/native-builds.md)
10. [Backends and support matrix](compiler/backends-and-support.md)
11. [Diagnostics](compiler/diagnostics.md)

### Metadata and compiler annotations

1. [Meta-attribute overview](meta-attributes/README.md)
2. [`meta test`](meta-attributes/test.md)
3. [`meta target(...)`](meta-attributes/target.md)
4. [`meta fault(...)`](meta-attributes/fault.md)
5. [`meta limitless(...)`](meta-attributes/limitless.md)

### Using the standard library

1. [Standard-library overview](library/README.md)
2. [IO](library/io/README.md)
3. [Filesystem](library/filesystem/README.md)
4. [Paths](library/path/README.md)
5. [Strings and UTF-8](library/string/README.md)
6. [Time](library/time/README.md)
7. [Regions](library/region/README.md)
8. [Boxes for large values](library/boxed/README.md)
9. [Wire](library/wire/README.md)
10. [Errors and results](library/errors/README.md)

### Coding-agent reference

1. [Agent reading order](agent-reference/reading-order.md)
2. [Source-change checklist](agent-reference/source-change-checklist.md)
3. [Evidence and scope](agent-reference/evidence-and-scope.md)
4. [Repository boundaries](agent-reference/repository-boundaries.md)
5. [Diagnostic decision tree](agent-reference/diagnostic-decision-tree.md)
6. [Using Actus with an agent (MCP)](workflow/agent-protocol.md)

## Shared terminology

Use [the terminology page](terminology.md) for the words and notation used
throughout the handbook.

## Categories

- [Language](language/README.md)
- [Ownership](ownership/README.md)
- [Modules](modules/README.md)
- [Standard library](library/README.md)
- [Detailed library guides](library/README.md)
- [Compiler](compiler/README.md)
- [Workflow](workflow/README.md)
- [Agent reference](agent-reference/README.md)

## How to read examples

Examples in this handbook use current Actus syntax. When an example is tied
to a package, runtime profile, target, or standard-library module, the text
states the required project setup beside the example.

Actus-specific terms are defined in ordinary language before their detailed
rules are introduced. Links point to the focused page for the complete
contract.

### How the examples are checked

Every code block of this handbook whose language is `actus` is checked by
the compiler's own test suite (`tests/guide_examples.rs`, ADR-0123); a block
whose language is `act` is read the same way. The words after the language
on the opening line say how the block is checked:

- `compiles`: the block is a complete program and passes `actus check`.
- `fails=E####`: the block is a complete program and `actus check` reports
  `E####` as its first error, inside the block.
- `fragment`: the block is a piece of a program, such as a list of
  signatures, a use site with `...` in place of arguments, or one attribute
  shown on its own. It is shown, not checked.
- no word: the block must parse, either as a source file or as the statements
  of a verb body.

The other markers of the diagnostic catalog apply unchanged: `file=` names
the project file a block is written to, so several blocks under one heading
form one project; `strict`, `llvm`, `,build` and `,test` select the command,
as described in ADR-0123. Mark a block `fragment` only when it cannot be a
whole program; prefer a block that parses.

## Source and implementation references

- [Guide migration map](source-map.md)
- [Compiler pipeline](../architecture/compiler-pipeline.md)
- [Language documents](../language/alpha-user-guide.md)
- [Examples](../../examples/)
- [Standard-library source](../../library/std/src/)
- [Tests](../../tests/)

The migration map records where the original coding guide belongs in this
handbook. The handbook pages are the reader-facing entry point; implementation
source and tests remain the detailed references for compiler behavior.
