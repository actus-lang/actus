# ADR-0148: A Typed Mid-Level IR Between Analysis and Code Generation

- Status: Accepted (M0); implementation M1 to M7 is the theme of 0.9.0
- Date: 2026-12-09
- Scope: compiler phase boundaries (AGENTS.md sections 1 and 11), the
  representation that ownership, cleanup, `?`, conditional values,
  constructor typing and monomorphization work on, and how diagnostics keep
  their spans
- Release: adopted in 0.8.0 (this ADR only); implemented as the 0.9.0 theme

The design rules below are labelled [R1] to [R10]. They are not yet
normative requirements: each gets its `REQ-` identifier (area `CG`, `OWN` or
`CLEAN`) in the migration step that implements it, together with the test
that verifies it.

## Context

### The pipeline as it is

The compiler has one tree, the AST, and one backend-neutral CFG, the
`BackendModule` (`src/codegen/contract`: blocks, block parameters, 44
instruction kinds), which LLVM and Cranelift both emit. Everything between the
two is done on the AST, by rewriting it, analysing it again and looking facts
up by source span.

1. **Parse and resolve.** The parser builds the AST. A type is a `TypeName`:
   a `String` name, argument `TypeName`s, an optional `reference_role`
   (`Option[abs T]`), a span and, after resolution, an optional
   `DeclarationId`. The module plan (`src/modules/aggregation`) loads each
   unit, copies the declarations it imports into the importer (an imported
   verb becomes a bodiless `ExternalVerbDecl`) and annotates identities.
2. **Rewrite before analysis.** `analyze_resolved` first runs
   `normalize_generated_locals` (`src/semantic/generated_locals.rs`), which
   rewrites each statement: generated `erg` locals for `abs` arguments
   (ADR-0066), every `?` nested in an expression hoisted into a generated
   local in evaluation order (`nested_tries.rs`), every arm of a conditional
   that holds a `?` turned into a block, and an `else if` with a `?` in its
   condition split into nested blocks (`conditional_tries.rs`).
3. **Analyse.** The `Analyzer` walks the rewritten AST and produces a
   `SemanticModel`: about 30 side tables (bindings, ownership history,
   borrows, loans, origins, argument roles, cleanup plans, explicit,
   replacement and temporary drops, return and loop unwind plans, generic
   instances, literal and conditional facts, receiver calls ...). They are
   keyed by `SourceSpan`, by binding name or by index into the binding list.
4. **Check.** `analyze_compilation_plan` (`src/modules/aggregation/plan/validation.rs`)
   runs `crate::codegen::normalize_program` on each program (a code-generation
   pass called from the module layer) and analyses the caller, every unit, and
   every imported unit again with the root's performances added.
5. **Build.** After the check, `generic_inputs` (`src/cli/build/emission/shared.rs`)
   normalizes and analyses every unit again to collect generic instances.
   `lower_unit_module` then, per unit:
   - normalizes again (`src/codegen/result_constructors`): appends the
     generated serialization verbs as AST, rewrites contextual `Ok`/`Err`
     into constructors using `KnownTypes`, a by-name type resolver of its own
     inside code generation, and inlines constants;
   - specializes generic verbs by substituting `TypeName`s in the AST and
     naming instances by canonical strings (`src/codegen/generic`);
   - analyses the specialized program a third time
     (`src/codegen/shared_lowering/orchestration.rs`; a failure is reported as
     "internal compiler error: semantic validation invariant violated");
   - lowers each body: `normalize_block` hoists every conditional value that
     is not the whole value of its statement into a generated binding
     (`src/codegen/body/case/hoist.rs`), and the
     lowering walks the AST, asking the side tables by span what to release
     where, and computing the rest itself (literal types, fresh owners, heap
     blocks of large aggregates, loop header copies).

So a build analyses each unit at least three times, on three different ASTs,
and the code generator holds a second type resolver and a second ownership
model (the "owns a heap block" set, fresh-owner detection). The dependency
directions of AGENTS.md section 1 are crossed three times: the module layer
calls code generation (`normalize_program`), code generation calls the
analyzer, and the analyzer calls the module registry
(`DeclarationRegistry::resolve_standalone` in `semantic::analyze`).

### What the bugs say

The bugs the audit lists fall into five classes, each a consequence of the
design above rather than of one mistake:

| class | bugs | cause |
| --- | --- | --- |
| rewrite before analysis changes the program the reader wrote | #211, #219, #225, #226 | the `?` and arm rewrites create statements and names; their value, type or visibility differs from the written expression |
| types computed twice | #222, #224, #227, #238 | analysis knows the type of every place; code generation re-infers it by name (`KnownTypes`, literal typing) and misses cases |
| types as strings | #179, #223, #231, #232, #243, #247, #254 | flattened spellings lose spans; a type parameter `T` and a declaration `T` are compared by spelling; a private name is compared by spelling |
| facts re-derived after analysis | #216, #217, #228, #230, #235–#250, #256 | fresh owners, layouts, generic calls of performed methods, heap blocks: code generation decides what analysis did not record |
| analysis repeated on a different program | #230 and the "invariant violated" class | the program analysed for the build is not the one `check` accepted |

A fix of one bug adds one more case to a rewrite or to a re-derivation, which
is why each fix in the last two weeks touched both `src/semantic` and
`src/codegen` and why `check` and `build` keep disagreeing.

## The model

The role model describes actions and their participants. Code is a sequence
of actions; each action has participants with roles; each participant is in a
state before and after the action. The model has no notion of "statement
rewriting": `erg x = f(a: load()?);` is three actions in a fixed order
(`load`, the decision of `?`, `f`), and each one changes participant states.

```text
erg x = f(a: dat load()?);
  action load:     result r = Active (fresh owner)
  action ?:        r is Ok(v)  -> v = Active, r consumed
                   r is Err(e) -> e handed to the caller, every live owner
                                  released in reverse order, verb left
  action f:        v handed over (dat) -> v = Moved
  binding:         x = Active
```

The AST holds the sentence as written. What the analysis and the code
generator both need is the sequence of actions with their participants: a
control-flow graph whose nodes are actions, whose edges are the paths a `?`,
an `if`, a `case`, a `break` or a `return` can take, and whose locals are the
participants with their roles. Today each phase rebuilds that sequence from
the sentence on its own, and the two rebuilds disagree. A MIR is that
sequence, built once.

The role vocabulary maps onto it directly, and stays on participants:

- a **local** is a participant: a parameter with its declared role, a binding
  with its role (`erg`, `abs`), or a temporary that holds an action's result;
- a **call** lists its arguments as (operand, role) pairs, the role written at
  the call site (`f(x: dat b)`), and its result's role (owned or an `abs` view
  with its origins);
- a **type** carries no role. A role belongs to the place where a value takes
  part, and inside a type that place is a slot: the `abs` of `Option[abs T]`
  belongs to the payload slot of the `Option`, as the `abs` of a view field
  belongs to the field (see "M1: types");
- a **scalar** is a value (ADR-0126): its operands are copies and carry no
  role and no state.

States (Active, Moved, Partially moved, Dropped; Mutable, Frozen, Suspended)
are the facts of a forward dataflow over the graph. An exit list (ADR-0125) is
the set of owners that are Active on the edge that leaves a scope, in reverse
order of declaration; the MIR makes it explicit as `End` statements on that
edge, which code generation executes and never computes (REQ-CG-0007 holds by
construction).

## Decision

### Options

**Option 1: a full MIR, with ownership and cleanup on it.** Type checking
stays on the AST and records the type of every expression; a MIR is built from
the typed AST; ownership, views, loans, cleanup, effects and call-graph checks
run on the MIR; monomorphization substitutes MIR bodies; code generation
translates MIR to the existing `BackendModule`. All five bug classes lose their
cause.

**Option 2: a MIR for code generation only.** The MIR is built after today's
analysis and replaces the AST lowering, the hoisting, `KnownTypes` and the
AST specialization. Ownership stays on the AST, with its rewrites before
analysis, and its facts are carried onto the MIR by node id. Classes 2, 4 and
5 lose their cause; class 1 stays.

**Option 3: a typed AST.** Node ids, interned types and a typed expression
table; delete `KnownTypes` and string type names; no CFG. Classes 2 and 3
lose their cause; hoisting, the `?` rewrite and the repeated analysis stay.

The three are nested: Option 3 is the first two steps of Option 2, and
Option 2 is the first steps of Option 1. The owner can stop after any step.

### Decision taken

**Option 1** is adopted, reached through the steps below, with a parity gate at each
step so that no test changes and no program changes its result unless the
owner has seen the program first.

### What the MIR holds

[R1] **Bodies.** One MIR body per verb, performed method, drop contract and
generated serialization verb, and one per generic instance after
monomorphization. A body has locals, basic blocks and a return slot.

[R2] **Types.** An interned type id per type, built from `DeclarationId`s and
resolved arguments. A type parameter of a generic body is the identity of that
parameter of its declaration. No type is a string; no type holds a role: each
argument records how its slot holds the type (see "M1: types").

[R3] **Locals are participants.** Each local records its type, its kind
(parameter with its declared role, binding with its role and written name,
temporary with the span of the expression it holds) and whether it is a
scalar value.

[R4] **Statements.** `Assign(place, rvalue)`, `StorageLive`, `StorageDead`,
`End(place)` (the release of an owner, with the drop contract or runtime
bridge resolved), and `Freeze`/`Thaw` of an origin for a view whose scope is
longer than a call. Rvalues: copy of a scalar, move, view (`abs`), struct and
enum construction with the resolved constructor and type, arithmetic,
comparison, cast, length, index.

[R5] **Terminators.** `Goto`, `SwitchBool`, `SwitchTag` (enum tag, `?`,
`case`), `Call { callee, arguments: [(operand, role)], result, next }` where
the callee is a `DeclarationId` with type arguments, a role method (role,
method, receiver) or a runtime bridge symbol, `Return`, and `Trap` (an
exhaustiveness or bounds failure).

[R6] **Spans and origins.** Every statement and terminator carries the span
of the source construct it comes from and an origin: written, the `?` at a
span, the conditional at a span, the argument at a span. A diagnostic names a
participant by its written binding, or describes a temporary as "the value of
the expression at <span>". No generated name reaches a diagnostic or a
reader (bug #211 cannot recur).

### Which passes move onto the MIR

[R7] **Lowering of control flow, once.** The MIR builder lowers `?` (a
`SwitchTag` with an early-return edge), `&&`/`||` (branches), `if` and `case`
values (a merge block that receives the arm's value), `break`/`continue`
(edges to loop exits), and arms that leave (no edge to the merge). This
replaces `nested_tries`, `conditional_tries`, the `?` part of
`generated_locals`, and the hoisting of `src/codegen/body/case`. The
evaluation order is the order of the graph.

[R8] **Constructor typing, once.** The type checker resolves every contextual
`Ok`, `Err`, `Some`, `None`, literal and generic argument at the place it
takes part in and records it per expression; the MIR builder reads it. This
replaces `src/codegen/result_constructors` and the literal typing of code
generation.

[R9] **Ownership, views, loans and cleanup on the MIR.** A forward dataflow
computes the states of [The model] per local and field path, reports the
existing diagnostics with the same codes and spans, and inserts `End`
statements on every exit edge (drop elaboration). There are no drop flags
(REQ-CLEAN-0024): an owner Active on one incoming edge of a join and Moved on
another is rejected as today. Call-graph checks (effects, `meta realtime`,
`meta bounded`, `meta stack_limit`, drop-contract reentry) read call
terminators keyed by `DeclarationId`.

[R10] **Monomorphization on the MIR.** A generic body is analysed once, on
`Param` types; an instance substitutes the types of the analysed body and is
not analysed again. Analysis of the generic body treats a `T` as an owner;
an instance at a scalar type turns its moves into copies, which accepts no
program the generic analysis rejected. Generic instances are discovered from
call terminators.

Code generation becomes a translation from MIR to `BackendModule`: layouts,
calling conventions, runtime bridges. It decides nothing about ownership,
types or order.

### Pipeline after the change

```text
lexer -> parser -> AST -> module plan (resolve) -> type check (AST, typed table)
      -> MIR build -> ownership / effects / call-graph checks (MIR)
      -> monomorphize (MIR) -> codegen (MIR -> BackendModule -> LLVM | Cranelift)
```

Every arrow points forward. `check`, `build`, `test`, the LSP and MCP stop
after "ownership / effects / call-graph checks"; `build` continues on the same
MIR. AGENTS.md section 1 is updated in the same change (it also still names a
C99 back end).

## Migration, step by step

Each step ends with every test green, the std strict suite and the
downstream corpus built and run, and no snapshot changed unless the owner approved the diff. A program
that changes its check result is shown to the owner before the step lands.

| step | content | gate | size |
| --- | --- | --- | --- |
| M0 (0.8.0) | adopt this ADR | none | docs only |
| M1 | node ids on expressions and statements; the type checker records the type of every expression, the resolved callee of every call and the resolved constructor type; interned type ids next to `TypeName` | a test asserts every expression of the corpus has a type | +1 200 lines |
| M2 | MIR types, builder from (AST, typed table, `SemanticModel`), validator (typed locals, terminated blocks, spans present), printer for tests | every program of the corpus builds valid MIR; ~40 MIR snapshot tests | +3 000 lines |
| M3 | MIR to `BackendModule`; both lowerings run side by side; switch when outputs agree; delete the AST lowering, hoisting and `result_constructors` | every native test runs both pipelines on both back ends and compares exit status and output; then the old path is deleted | +7 000, -13 000 lines |
| M4 | ownership, views, loans and cleanup as MIR dataflow, in shadow mode; then authoritative | diagnostics (code and span) and exit lists equal on the whole corpus, std and the downstream corpus; deviations listed for the owner | +9 000, -11 000 lines |
| M5 | delete the rewrites before analysis (`?`, arms, generated locals for `abs` arguments) | as M4 | -3 000 lines |
| M6 | monomorphization on MIR; delete `src/codegen/generic` specialization and the repeated analyses in `generic_inputs` and `orchestration.rs` | as M3 | +1 500, -2 000 lines |
| M7 | call-graph checks on MIR, keyed by `DeclarationId`; the per-unit facts of ADR-0149 come from MIR | as M4 | +1 000, -1 500 lines |

In total roughly +23 000 and -31 000 lines. M3 and M4 carry the risk; each is
split into sub-steps by construct (straight-line code, calls, conditionals,
loops, `?`, generics, performances, serialization) so that the parity gate
can run per construct.

## M1: node identities

Step M1 gives the nodes of the AST identities, so that the facts the type
checker records (M1) and the MIR builder reads (M2) name a node and not a
source span. A span cannot name a node: a node the compiler makes stands at
the span of the node it was made from, which is why the analysis keys its
tables by scope and span today.

**Who owns a node.** The model describes one action at a time: a verb is an
action, and the participants and the steps written in its body belong to it.
The MIR has one body per verb ([R1]), so a node belongs to the declaration it
is written in: a verb, a method of a `perform`, a constant (its initializer) or
a pack (the default values of its fields). An identity is unique inside its
owner and means nothing outside it; a fact is recorded under the owner and the
identity.

- [REQ-CG-0048] Every expression, statement, block, place, pattern, pattern
  binding, `case` branch and `for` binding of a declaration has an identity
  that the declaration gave it when the node was made. A node keeps its
  identity for as long as it exists, and no two nodes of one owner share one.
  A `loop` and a block statement are their block and have its identity; a
  place read as an expression is the same node and keeps its identity.

What follows from the rule for the passes that make nodes, until M3 and M5
delete them:

- A node that is rebuilt, or that changes its form where it stands (an `&&`
  written as an `if`, a dotted spelling resolved to a constructor), is the
  same node and keeps its identity.
- A node that a pass adds to a body (a generated local, a hoisted statement, a
  block made from an arm) takes a new identity from the owner of the body.
- A copy of a node, in the same owner or in another one (the initializer of a
  constant inlined into a verb), is made of new nodes: each takes a new
  identity from the owner that receives it.
- A body copied whole into a new declaration (an instance of a generic verb)
  has a new owner and keeps its identities.
- An operand that the analysis or the lowering makes in order to act on it
  once, and that never becomes part of a body (the zero an array loop counts
  from, the literal a pattern is compared with), takes an identity past those
  the owner gave to the nodes of its body, so it never equals one of them. No
  fact about such an operand outlives the action it was made for. The lowering
  makes none once it reads the MIR (M3); the analysis makes none after M4.

There is no "not yet numbered" identity and no pass that numbers a program
afterwards: such a state would let a fact be recorded under an identity that
names nothing. `Program::node_identity_faults` reports every node that breaks
the rule, and the phases assert in test builds that it reports none, so every
test program of the repository checks the rule at every phase boundary.

Comparison only: rustc names a HIR node by its owner and a local index for
the same structural reason, that tables are kept per body. The reason here is
[R1] and the model above.

## M1: types

**Who holds a role.** A type names what a value is. A role says how a value
takes part, so it belongs to the place where the value takes part: a parameter,
an argument, a binding, a field, a payload. A type argument is such a place
too. In `Option[abs Page]` the payload slot of the `Option` observes a `Page`
that another owner keeps; nothing is said about `Page` itself, and there is no
type "`abs Page`". A struct says the same of a view field, `abs page: Page`.
The spelling is used at any depth and with different roles side by side
(`Array[Option[abs T], 4]`, `Result[Option[abs Page], IoError]`), so one
property of the participant that has the whole value cannot say it: the array
above is owned, and each of its elements observes.

- [REQ-CG-0049] A type is the declaration it names (a declared type, a
  builtin, a type parameter, the value of a capacity) and, for each of its
  type arguments, the type the slot holds and how the slot holds it: it owns
  the value, observes it (`abs`) or is lent it (`ins`). A type holds no role of
  its own; the role written before a whole type is how the slot or the
  participant that has it holds it. One type has one identity, whatever path,
  spelling or source span names it, and a name that is not resolved to a
  declaration has none. `erg` and `dat` are roles of an action and never stand
  in a slot.

The source does not change: `Option[abs Page]` stays the spelling of an
`Option` whose payload observes a `Page`. This closes the open question of
`Option[abs T]` below.

## Programs that change

None by intent. Each step is a refactoring with a parity gate. Where the
parity gate finds a program that the old pipeline accepted and built wrong,
or rejected only because of a rewrite artifact, the difference is a bug fix
of its own, shown to the owner with the program before it lands.

## What changes besides code

- **Tests.** The parity harness (M3, M4) is new test infrastructure (about
  1 500 lines). Tests that assert generated names or rewrite shapes
  (`nested_tries`, `conditional_tries`, `hoist` unit tests, `result_constructors`
  tests) are replaced by MIR snapshot tests. Native and diagnostic tests do
  not change.
- **Docs.** AGENTS.md section 1 and 2 (pipeline and source structure);
  `docs/guide` compiler chapters; chapter 01 section 5 of the Manuscript
  (pipeline diagram); ADR-0066 (generated locals become MIR temporaries),
  ADR-0133 (conditional values), ADR-0136 (contextual constructors), ADR-0125
  (where exit lists are computed): each gets a dated note.
- **Traceability.** Rules whose enforcing code moves keep their identifiers;
  the doc comments move with the code.

## What existing programs feel

Nothing in their source. The standard library and the largest downstream
programs are part of the parity corpus: the std strict suite and their builds
and tests run at every step. Build time falls: today each unit is analysed at
least three times per build; after M6 once.

## Consequences

- One representation of the action sequence, built once; analysis and code
  generation can no longer disagree about evaluation order, types or releases.
- Code generation is a translation again (REQ-CG-0007 by construction).
- The reverse dependencies modules -> codegen, codegen -> semantic and
  semantic -> modules disappear.
- A DO-330 qualification argument gets a single intermediate form whose
  invariants (typed locals, explicit `End`s, spans) are checked by a validator.
- 0.9.0 is a refactoring release: few language changes should land while M3
  and M4 are in progress.
- During M3 and M4 two implementations exist side by side; the parity harness
  doubles native test time until the old path is deleted.

## Open questions

- **`Option[abs T]`.** Decided on 2026-12-21 (see "M1: types"): the role
  belongs to the slot of the type argument, and the source spelling stays.
- **Where type checking lives.** This ADR keeps it on the AST. Moving it onto
  a typed tree of its own is not needed for any bug class above.

## Alternatives Considered

- **Option 2 (MIR for code generation only).** Not adopted as the end state:
  the `?` and arm rewrites stay, so class 1 stays, and ownership facts still
  travel by key from one representation to another. It is the natural stop
  if M4 turns out larger than estimated.
- **Option 3 (typed AST only).** Not adopted as the end state: the CFG is the
  shape of the action sequence; without it, every new control-flow form
  needs a rewrite and a matching lowering rule.
- **Keep fixing bugs case by case.** Every fix of the last two weeks added a
  case to two places; the cost grows with the language.
- **Comparison only.** Rust checks borrows on MIR, Swift on SIL, and both
  build the CFG once from a typed tree. Those designs are not the reason here;
  the reason is that the model is a sequence of actions with participants, and
  the compiler should have one representation of that sequence.
