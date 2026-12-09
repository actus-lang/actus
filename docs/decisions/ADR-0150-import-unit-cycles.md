# ADR-0150: Cycles Between Import Units

- Status: Accepted, implementation after ADR-0149
- Date: 2026-12-09
- Scope: the graph of import units (the top-level modules of a package and the
  packages it depends on), the rejection of a cycle in it, and its diagnostic
- Bug: #233

## Context

`docs/language/style-and-conventions.md` says that circular imports must
produce a deterministic diagnostic, and Phase 20 deferred the rejection to
Gate 20.3, which never took it up. The compiler accepts cycles: the plan
builder (`collect_unit` in `src/modules/aggregation/plan/compilation.rs`)
loads each module once and, on a second visit, only appends its declarations.
A two-module cycle, `a` imports `b` and `b` imports `a`, passes `check`, builds
and runs.

What accepting a cycle costs today is narrow. Each module unit is analysed with
the verbs of other units as bodiless declarations, so the call-graph rules
stop at the module boundary: a drop contract that reaches its own type through
another module, and a `meta realtime` verb that reaches itself through another
module, are accepted. ADR-0149 fixes those for every program, cycle or not,
because a library can also call back into its importer through a `dynamic`
role or a role-bound generic without any import cycle. Types are not affected:
a struct that holds itself by value through another module is rejected with
`E1044` across modules as in one.

A cycle between directory modules is also a common and harmless shape inside
one layer of a program: a child module that imports the parent that opens it,
to reach declarations in the parent's own files, or two sibling modules of one
layer that use each other's declarations. Rejecting every cycle between
directory modules would forbid those shapes, which say nothing more than that
the modules of one layer refer to one another, as the sibling files of one
module do.

## The model

The model speaks about actions and their participants; an import is neither.
It does not forbid a cycle by itself. The argument is about what a reader and
the compiler need in order to state what an action does.

A verb's signature declares a role for each participant, and each
participant's type is declared somewhere. To say what the action does to a
participant, the reader needs the participant's type, its drop contract (the
last action of its owner) and the verbs the action reaches. When the layers of
a program form no cycle, all of that lies in the verb's own layer and the
layers below it, except the role implementations that a `dynamic` or generic
call reaches in a layer above, which the call names by their role. The
description of an action is then complete once its layer and the layers below
are, and nothing above a layer can change what its actions do.

A cycle between layers removes that order: the actions of one layer depend on
the actions of the other, and neither can be understood or checked first.
Inside one layer the modules are written and read together, like the files of
one module, and their mutual references carry no such cost.

The layer of a program is its import unit, defined below. The rule is a
structural one chosen for the model's benefit, not derived from a role.

## Decision

[REQ-MOD-0024] Every module of a compilation plan belongs to exactly one
import unit:

- each package that the package being compiled depends on (the standard
  library, a registry package, a path dependency) is one import unit;
- in the package being compiled, the entry file and the other files at the
  source root form the root unit;
- each top-level module (a directory directly under the source root) forms one
  import unit together with every child directory module that its facade
  opens, and, through the facades of those children, every module they open
  in turn; a module's `tests` directory belongs to the module's unit;
- a nested directory module that its parent's facade does not open forms an
  import unit of its own, with the modules that its facade opens.

The import-unit graph has an edge from unit `U` to unit `V` when a file of a
module of `U` imports a module of `V` and `V` is not `U` (any form of import:
plain, `open`, selected, aliased or grouped). An import inside one unit, a
facade opening and an import of the module's own path are never edges.

[REQ-MOD-0025] The import-unit graph of every compilation plan is acyclic. A
cycle is rejected with `E1162` by `check`, `build`, `test`, the LSP and MCP
alike, before any module is analysed. A cycle between modules of one import
unit is not rejected.

[REQ-DIAG-0027] The reported cycle is chosen deterministically: among the
strongly connected groups of the import-unit graph, the group that contains
the unit with the smallest name (by byte order; the root unit sorts first);
in it, the shortest cycle through that unit, ties broken by the smaller next
unit name. The diagnostic is placed at the first import (by file path, then
line) in the starting unit that names a module of the next unit; its message
lists the whole cycle, for example "import cycle between units: `a` -> `b` ->
`a`", and a note points at one such import for each further edge. Only that
cycle is reported; another one appears once the first is broken.

`actus explain E1162` says what an import unit is, which imports count, and
the two usual fixes: move the declarations both units need into a unit below
both, or move one of the dependencies into the unit that needs it.

## Programs that change

Newly rejected with `E1162`:

```text
top-level module a imports b; top-level module b imports a
a imports b; b imports c; c imports a                     (three units)
a::x imports b; b imports a, where a's facade opens x      (through a child)
two packages that depend on each other through path dependencies
```

Not rejected:

```text
p's facade opens child p::c; a file of p::c imports p       (one unit)
p's facade opens p::m and p::n; p::m imports p::n and p::n imports p::m
a file that imports its own module's path
a library that calls back into its importer through a dynamic role
```

Newly accepted: none.

The standard library and every fixture project of the repository have no
cycle between import units.

## What changes, with a rough size

| part | change | size |
| --- | --- | --- |
| modules | assign each loaded module its import unit; build the unit graph; strongly connected groups; the deterministic choice of REQ-DIAG-0027; a module error for the cycle | +250 lines (a new file in `src/modules/aggregation/plan/`) |
| diagnostics | `E1162` in the code registry, message, notes, catalogue page and `actus explain` text | +100 lines |
| tests | negatives for each rejected shape above; positives for each accepted shape; determinism (the same diagnostic whichever unit the root imports first); the same code from `check`, `build`, the LSP and MCP | +10 tests |
| docs | the style guide's rule refers to import units and to this ADR; Phase 20's deferred item closed; the module chapter of the guide | ~80 lines |

About 600 lines including tests; one to two days, after ADR-0149.

## Consequences

- The documented promise holds, at the level of import units; Phase 20's
  deferred item is closed.
- Import units can be analysed, summarised and cached in dependency order, and
  ADR-0149's per-unit facts of one import unit depend only on units below it.
- The modules of one layer keep referring to one another freely.
- A cycle inside an import unit still leaves the per-module analysis blind at
  the module boundary; ADR-0149's program-wide search covers it.

## Alternatives Considered

- **Reject every cycle between directory modules.** Would forbid a child
  module that imports the parent that opens it, and two siblings of one layer
  that use each other, which are cohesive shapes of one layer. It buys no
  correctness that ADR-0149 does not already give.
- **Reject cycles of imports between directory modules but not facade
  openings.** Keeps a parent-child loop legal while forbidding sibling loops in
  the same layer; the line has no meaning for the reader.
- **Accept every cycle.** Sound once ADR-0149 lands, but gives up the
  dependency order between layers and the documented promise.
- **Warn instead of reject.** A warning carried permanently gives neither the
  order nor the promise.
- **Comparison only.** Go rejects import cycles between packages; Rust allows
  cycles between the modules of one crate and forbids them between crates,
  which is close in shape to this rule. The reason here is the order between
  layers that the description of an action needs.
