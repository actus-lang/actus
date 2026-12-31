# ADR-0149: Drop-Contract Reentry and Recursion Contracts Across Modules

- Status: Accepted, implementation in 0.8.0
- Date: 2026-12-09
- Scope: REQ-CLEAN-0052 (`E1157`, ADR-0125) and the recursion contracts of
  `meta realtime`, `meta bounded` and `meta stack_limit` across module units; what each
  unit's analysis exports, where the program-wide search runs, and the phase
  boundary between per-unit analysis and code generation (AGENTS.md
  section 11)
- Bug: #229, part 2

REQ-CLEAN-0052 itself is unchanged; this ADR changes where it is enforced.
A *module unit* below is one directory module as the compiler analyses it
(`ModuleUnit`); the import units of ADR-0150 group several of them.

## Context

REQ-CLEAN-0052 rejects a drop contract whose releases run the same contract
again. The check (`src/semantic/analyzer/bounded/drop_reentry.rs`) builds a
call graph of one program, collects the owners that end in each body, and
searches from each contract, entering generic verbs with the type arguments of
the call (bug #229, part 1).

The program it searches is one unit. The module plan copies the declarations
a unit imports into it, and an imported verb becomes a bodiless
`ExternalVerbDecl` (`caller_declaration` in
`src/modules/aggregation/declarations.rs`). `analyze_compilation_plan`
analyses each unit on its own. So the search stops at the first call into
another module. Measured on `97553ca2`:

| shape | `check` | run |
| --- | --- | --- |
| module `a` declares `Node` and its drop contract, which calls `b::churn`; `b` imports `a` and `churn` makes and ends an `a::Node` (module cycle) | accepted | recurses until the stack overflows (261 709 lines printed) |
| the same, with `churn` handing the new `Node` to a generic `consume[T](dat x: T)` of `b` (cycle and generic) | accepted | stack overflow |
| the root declares `Node`, a role implementation that makes a `Node`, and a drop contract that calls `lib::say(who: abs self)`; `lib` (which imports nothing) calls the role method through `dynamic` dispatch (no cycle) | accepted | stack overflow |
| the root's drop contract hands a new `Node` to `lib::consume[Node]`, a generic verb of a module that imports nothing (no cycle) | accepted | build fails with an internal error (below) |
| each of the above written in one module | `E1157` | not built |

The last row's build failure is a separate bug: a generic verb of another
module that releases a `dat T`, instantiated at a type of the root with a drop
contract, stops the build with "LLVM cleanup bridge
`actus_mod_3_lib__performance_drop__Drop_Node` is unavailable", even when no
drop contract is involved in the call (the root's `main` calls
`lib::consume[Node](x: dat n)`). It is tracked as a bug of its own.

The same blindness affects every call-graph check. A `meta realtime` verb
`a::ping` that calls `b::pong`, which calls `a::ping`, is accepted; written in
one module it is `E1129`. `meta bounded` and `meta stack_limit` recursion use
the same per-unit `CallGraph` (`src/semantic/analyzer/bounded/graph.rs`).

Only verbs lose their bodies at the module boundary. Types keep theirs: a
struct `a::A` holding a `b::B` holding an `a::A` is rejected with `E1044`
across modules as in one.

## The model

The drop contract of `T` is the last action of an owner of `T`. The owner
takes part as `ins self`: lent to the action, gone when the action ends. A new
owner of `T` whose end lies inside that action has the same last action
waiting at its own end, so the action starts itself again before it ends.

```text
drop(ins self: Node)          self = Suspended (lent to its own ending)
  b::churn(id: abs self.id)   self.id observed, nothing handed over
    erg n = a::make(..)       n = Active, a new Node
    end of churn              n ends -> drop(ins self: n) starts
                              -> b::churn again -> ...
```

Which module declares `churn`, `make` or `say` changes nothing in this table:
the participants, their roles and their states are the same. A module is a
unit of naming and visibility, not a boundary of an action. A rule about what
an action does to its participants therefore has to see the whole action, and
the whole action of a drop contract is every body its calls reach, in any
module, including role implementations that a dynamic or generic call reaches
back in the importer.

Lending stays lending across modules: a verb of another module that receives
`self` or a field of it with `ins` or `abs` releases nothing of `T`
(the standard library's `file_close(self: ins self)` and
`remove_dir(path: abs self.path)` stay valid).

## Decision

### Options

**Option 1: per-unit summaries and one program-wide search.** Each unit's
analysis exports, for each body it owns, the facts the search needs, keyed by
declaration identity. After every unit is analysed, one search runs over the
summaries of all units.

**Option 2: give imported verbs their bodies.** Copy imported verbs with their
bodies (and the bodies they reach) into each importer and analyse them there.
Each unit then re-analyses its whole dependency tree in its own scope, which
breaks the internal scope of each module (private helpers, private types and
runtime bridges are only resolvable inside their module, ADR-0047), multiplies
analysis cost by the depth of the tree, and still misses role
implementations that live in the importer of a library (the dynamic-dispatch
row above) unless the root's bodies are copied down as well.

**Option 3: a run-time guard.** Mark a type as "being dropped" and trap on
reentry. A drop flag in all but name: hidden run-time state, a branch at every
release and a failure at run time instead of at `check`. REQ-CLEAN-0024
rejects it.

### Decision taken

**Option 1**, including the recursion contracts.

### Rules

[REQ-MOD-0022] Analysing a module unit produces, besides its `SemanticModel`, a `UnitFacts`
record that describes each body the unit defines (verbs, performed methods,
drop contracts), keyed by the body's `DeclarationId`, or for a performed
method by (role `DeclarationId`, target type identity, method name):

- **releases**: each owner that ends in the body (exit lists, explicit drops,
  replaced values, temporaries), as a canonical type identity with type
  arguments, possibly `Param(n)`, and the span where the body creates or
  receives it;
- **call edges**: each call, with its callee (a `DeclarationId` and type
  arguments, or a role method key for a dynamic or role-bound generic call),
  its spelling and its span;
- **generic parameters** of the body;
- **drop contracts and role implementations** the unit declares, by type
  identity and role.

Everything is keyed by identity (ADR-0108, ADR-0141), never by spelling, so
`b::churn` in `a` and `churn` in `b` are the same key. A unit exports facts
only for the bodies it defines: an imported verb (`ExternalVerbDecl`)
contributes nothing, and its facts come from the unit that defines it.

[REQ-CLEAN-0086] REQ-CLEAN-0052 holds for the whole compilation plan. After all units of a compilation plan are analysed,
`analyze_compilation_plan` merges their `UnitFacts` and runs the
REQ-CLEAN-0052 search once over the merged graph. The edge of a `dynamic` call
expands to every implementation of the role in the program (every unit); a generic
edge is entered with its type arguments, read through the caller's own
substitution, as in bug #229 part 1. The search is the existing one, re-keyed
from strings to identities. A method of the role that bounds a type parameter
is the one of the type that the verb is given; only a `dynamic` receiver reaches
every implementation.

[REQ-DIAG-0026] `E1157` is reported in the unit and at the span of the drop contract
where today's check reports it (the place in the contract that starts the
path), and the message names the path across modules by qualified names
(`through b::churn`, `through lib::say, then Node's Speaker::speak`).
The search order is deterministic: units in plan order, contracts in
declaration order within a unit, edges in source order. The first violation
found is reported, as today.

[REQ-MOD-0023] `check`, `build`, `test`, the LSP and MCP report the same
program-stage diagnostics. They all reach analysis through
`analyze_compilation_plan` (`build` through `validate_compilation_plan` in
`src/cli/build/loading.rs`, `test` through `src/cli/test_runner/executable.rs`,
the LSP through `project::check::analyze_document_package`, MCP through
`src/mcp/tools/check.rs`). The search is added there and nowhere else, so all
five agree.

[REQ-MOD-0032] `actus test` judges the program of every test directory that holds
a selected test before it lists or runs a test. It judges that program as the
plan that builds it does: with its constants written in and with the verbs of
its serialization contracts. A fault in it is reported once, as `check` reports
it for the file, and no test runs. The units that the program imports are judged
when an executable is built (ADR-0121), so `--list` does not wait for them.

[REQ-EFF-0006] The recursion contracts of `meta realtime` (REQ-EFF-0005,
`E1129`), `meta bounded` (`E1130`) and `meta stack_limit` (`E1858`) are
checked on the same merged graph: a path of calls that leaves a module and
returns to a verb or method already on the path is a recursion as it is in
one module.

### The phase boundary

Today per-unit analysis is final: once a unit's `SemanticModel` exists,
nothing checks the program as a whole before code generation. This ADR adds
one stage:

```text
... -> semantic (per unit, exports UnitFacts) -> semantic (program: search
over all UnitFacts) -> codegen
```

The program stage is semantic code (`src/semantic/program_facts/`, new
directory: the facts types, the merge and the search), called by the module
layer, which already calls the analyzer for each unit. It depends only on
semantic types and `DeclarationId`; it does not call code generation, and
code generation does not call it. Its errors are `SemanticError`s rendered by
the existing diagnostics. The direction of every dependency stays forward.
AGENTS.md section 1 gets the program stage in its pipeline diagram. When the
MIR of ADR-0148 lands, `UnitFacts` is read from MIR call terminators and
`End` statements instead of the side tables; the program stage does not
change.

LSP: a unit's `UnitFacts` depends only on that unit's text and the interfaces
it imports, so it can be cached per unit and the program search rerun on each
edit; the search is linear in the number of edges and contracts.

## Programs that change

Newly rejected with `E1157` (accepted today, and each overflows the stack at
run time or fails to build):

- a drop contract that calls a verb of another module that makes and ends an
  owner of the contract's type, directly or through further verbs (module
  cycle);
- the same through a generic verb of another module, with the type argument
  written or inferred;
- a drop contract that passes `self` with `abs` to a verb of another module
  which calls, through `dynamic` dispatch or a role-bound generic, a role
  implementation that makes and ends an owner of the contract's type;
- a drop contract that hands a new owner of its own type to a generic verb of
  another module that releases its `dat` parameter.

Newly rejected with `E1129`, `E1130` or `E1858` (REQ-EFF-0006): a
`meta realtime`, `meta bounded` or `meta stack_limit` verb that reaches itself
through a verb of another module.

Newly accepted: none.

## What changes, with a rough size

| part | change | size |
| --- | --- | --- |
| semantic | `UnitFacts` types and extraction from the existing release and call data | +350 lines |
| semantic | re-key the search of `drop_reentry.rs` from names to identities; move it into the program stage; role-method expansion over all units | ~400 lines changed, +150 |
| modules | call the program stage from `analyze_compilation_plan`; keep the facts of each unit (today the models of the contextual analyses are dropped) | +80 lines |
| semantic | REQ-EFF-0006: recursion checks on the merged graph | +200 lines |
| diagnostics | `E1157` message with the cross-module path; `actus explain E1157` text | +40 lines |
| tests | negative: module cycle, cycle plus generic, dynamic dispatch without a cycle, generic without a cycle, a three-module chain; positive: lending `self` with `ins`/`abs` to another module, handing an owner of another type to another module, the five std drop contracts; LSP and MCP report the same `E1157`; realtime, bounded and stack-limit recursion across modules | +14 tests |
| docs | dated section in ADR-0125 for REQ-CLEAN-0052; the program stage in AGENTS.md section 1 and the compiler guide; diagnostics catalogue for `E1157` | ~150 lines |

About 1 300 lines including tests; three to four days. The separate build bug
(the cleanup bridge of a root type in a library's generic instance) should be
fixed first or alongside, so that the generic-without-cycle case has a run
test of its accepted counterpart.

## What existing programs feel

- The largest downstream programs declare no drop contract and no
  `meta realtime`, `meta bounded` or `meta stack_limit` verb; they feel
  nothing.
- The standard library has five drop contracts (`File`, `Directory`, `TemporaryFile`,
  `TemporaryDirectory`, `Walker`). They lend `self` or its fields to verbs of
  their own module (`file_close`, `close_dir`, `remove_file`, `remove_dir`),
  which in turn call runtime bridges. Each stays accepted; the program search
  walks the same calls it walks today, now keyed by identity.

## Consequences

- REQ-CLEAN-0052 holds for a program, not for a unit: no program that `check`
  accepts runs a drop contract into itself.
- The analysis gains a program stage after the per-unit stage. Later
  whole-program rules (effects through dynamic dispatch, recursion budgets)
  have a place to live without each unit re-analysing its dependencies.
- A unit's facts are a stable, cacheable product of its analysis.
- ADR-0150 (rejecting cycles between import units) lands after this ADR. It
  removes some cycle rows of the table but not the dynamic-dispatch and
  generic rows: a library calls back into its importer without a cycle, and
  modules of one import unit may still import each other.

## Alternatives Considered

- **Option 2 (bodies for imported verbs).** Rejected: it breaks module
  internal scope, multiplies analysis cost, and still misses callbacks into
  the importer.
- **Option 3 (run-time guard).** Rejected by REQ-CLEAN-0024 and by the rule
  that whether an ending ends follows from the text.
- **Reject cross-module calls in drop contracts.** Would reject the standard
  library's own contracts, which lend `self` to `file_close` and `remove_dir`.
  The model says lending is not a release; the check must tell them apart, not
  forbid them.
- **Comparison only.** Rust does not check drop reentry; it allows a `Drop`
  impl to recurse and overflow. That is a comparison, not a reason: the model
  says an ending must end.

## 2026-12-10: the drop contracts are implemented

REQ-MOD-0022, REQ-CLEAN-0086, REQ-DIAG-0026 and REQ-MOD-0023 are implemented:
`UnitFacts` and the search are in `src/semantic/program_facts/`. Two things
differ from the plan above.

- A call's facts do not say whether it hands a participant over. The search
  does not need it: an owner that is handed over ends in the body that
  receives it, and that body lists the release.
- Inside one unit a call of a role method keeps the edges it had, to every
  method of that name which the unit performs. Across units it reaches the
  methods of its role, by identity.

REQ-EFF-0006 was left for later.

## 2026-12-11: the recursion contracts are implemented

REQ-EFF-0006 is implemented in `src/semantic/program_facts/recursive_paths.rs`.
The diagnostic stands at the action of the verb with the contract that the path
begins with.

The end of an owner is an action too, and it is an action of the verb in which
the owner ends: the drop contract runs there, whatever module declares it. A
verb that ends an owner whose drop contract calls itself again and again has no
longest path, like one that makes the call itself.

- [REQ-EFF-0008] A path of calls of a verb with a recursion contract goes on
  through the drop contracts of the values that end in it, in one module and
  across modules.
