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
   `normalize_generated_locals` (`src/semantic/normalization/generated_locals.rs`), which
   rewrites each statement: generated `erg` locals for `abs` arguments
   (ADR-0066; removed on 2026-12-27 with REQ-OWN-0136), every `?` nested in an expression hoisted into a generated
   local in evaluation order (`normalization/tries/nested.rs`), every arm of a conditional
   that holds a `?` turned into a block, and an `else if` with a `?` in its
   condition split into nested blocks (`normalization/tries/conditional.rs`).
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
the sentence on its own, and the two rebuilds disagree. **MIRA**, the typed
mid-level IR (MIR) of Actus, is that sequence, built once.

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
order of declaration; MIRA makes it explicit as `End` statements on that
edge, which code generation executes and never computes (REQ-CG-0007 holds by
construction).

## Decision

### Options

**Option 1: MIRA in full, with ownership and cleanup on it.** Type checking
stays on the AST and records the type of every expression; MIRA is built from
the typed AST; ownership, views, loans, cleanup, effects and call-graph checks
run on MIRA; monomorphization substitutes its bodies; code generation
translates MIRA to the existing `BackendModule`. All five bug classes lose their
cause.

**Option 2: MIRA for code generation only.** It is built after today's
analysis and replaces the AST lowering, the hoisting, `KnownTypes` and the
AST specialization. Ownership stays on the AST, with its rewrites before
analysis, and its facts are carried onto MIRA by node id. Classes 2, 4 and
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

### What MIRA holds

[R1] **Bodies.** One body per verb, performed method, drop contract and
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
bridge resolved). `Freeze` and `Thaw` of an origin were planned too and are not
needed (see "M2: MIRA"). Rvalues: copy of a scalar, move, view (`abs`), struct and
enum construction with the resolved constructor and type, arithmetic,
comparison, cast, length, index.

[R5] **Terminators.** `Goto`, `SwitchBool`, `SwitchTag` (enum tag, `?`,
`case`), `Call { callee, arguments: [(operand, role)], result, next }` where
the callee is a `DeclarationId` with type arguments, a role method (role,
method, receiver) or a runtime bridge symbol, and `Return`. A `Trap` was planned
too and is not needed (see "M2: MIRA").

[R6] **Spans and origins.** Every statement and terminator carries the span
of the source construct it comes from and an origin: written, the `?` at a
span, the conditional at a span, the loop at a span. A diagnostic names a
participant by its written binding, or describes a temporary as "the value of
the expression at <span>". No generated name reaches a diagnostic or a
reader (bug #211 cannot recur).

### Which passes move onto MIRA

[R7] **Lowering of control flow, once.** The MIRA builder lowers `?` (a
`SwitchTag` with an early-return edge), `&&`/`||` (branches), `if` and `case`
values (a merge block that receives the arm's value), `break`/`continue`
(edges to loop exits), and arms that leave (no edge to the merge). This
replaces `normalization::tries::nested`, `normalization::tries::conditional`, the `?` part of
`normalization::generated_locals`, and the hoisting of `src/codegen/body/case`. The
evaluation order is the order of the graph.

[R8] **Constructor typing, once.** The type checker resolves every contextual
`Ok`, `Err`, `Some`, `None`, literal and generic argument at the place it
takes part in and records it per expression; the MIRA builder reads it. This
replaces `src/codegen/result_constructors` and the literal typing of code
generation. For `Ok` and `Err` this is done since 2026-12-27 (REQ-TYPE-0094 in
ADR-0136): the analysis writes the type it found into the program that it judged,
and the module is deleted.

[R9] **Ownership, views, loans and cleanup on MIRA.** A forward dataflow
computes the states of [The model] per local and field path, reports the
existing diagnostics with the same codes and spans, and inserts `End`
statements on every exit edge (drop elaboration). There are no drop flags
(REQ-CLEAN-0024): an owner Active on one incoming edge of a join and Moved on
another is rejected as today. Call-graph checks (effects, `meta realtime`,
`meta bounded`, `meta stack_limit`, drop-contract reentry) read call
terminators keyed by `DeclarationId`.

[R10] **Monomorphization on MIRA.** A generic body is analysed once, on
`Param` types; an instance substitutes the types of the analysed body and is
not analysed again. Analysis of the generic body treats a `T` as an owner;
an instance at a scalar type turns its moves into copies, which accepts no
program the generic analysis rejected. Generic instances are discovered from
call terminators.

Code generation becomes a translation from MIRA to `BackendModule`: layouts,
calling conventions, runtime bridges. It decides nothing about ownership,
types or order.

### Pipeline after the change

```text
lexer -> parser -> AST -> module plan (resolve) -> type check (AST, typed table)
      -> MIRA build -> ownership / effects / call-graph checks (MIRA)
      -> monomorphize (MIRA) -> codegen (MIRA -> BackendModule -> LLVM | Cranelift)
```

Every arrow points forward. `check`, `build`, `test`, the LSP and MCP stop
after "ownership / effects / call-graph checks"; `build` continues on the same
MIRA. AGENTS.md section 1 is updated in the same change (it also still names a
C99 back end).

## Migration, step by step

Each step ends with every test green, the std strict suite and the
downstream corpus built and run, and no snapshot changed unless the owner approved the diff. A program
that changes its check result is shown to the owner before the step lands.

| step | content | gate | size |
| --- | --- | --- | --- |
| M0 (0.8.0) | adopt this ADR | none | docs only |
| M1 (done on 2026-12-28) | node ids on expressions and statements; the type checker records the type of every expression, the resolved callee of every call and the resolved constructor type; interned type ids next to `TypeName` | a test asserts every expression of the corpus has a type | +1 200 lines |
| M2 (done on 2027-01-01) | MIRA types, builder from (AST, typed table, `SemanticModel`), validator (typed locals, terminated blocks, spans present), printer for tests | every program of the corpus builds valid MIRA (REQ-CG-0114); ~40 MIRA snapshot tests | +3 000 lines |
| M3 (done on 2027-01-02) | MIRA to `BackendModule`; both lowerings run side by side; switch when outputs agree; delete the AST lowering, hoisting and `result_constructors` | every native test runs both pipelines on both back ends and compares exit status and output; then the old path is deleted | +7 000, -13 000 lines |
| M4 | ownership, views, loans and cleanup as MIRA dataflow, in shadow mode; then authoritative | diagnostics (code and span) and exit lists equal on the whole corpus, std and the downstream corpus; deviations listed for the owner | +9 000, -11 000 lines |
| M5 | delete the rewrites before analysis (`?`, arms; the generated locals for `abs` arguments went in M1) | as M4 | -3 000 lines |
| M6 | monomorphization on MIRA; delete `src/codegen/generic` specialization and the repeated analyses in `generic_inputs` and `orchestration.rs` | as M3 | +1 500, -2 000 lines |
| M7 | call-graph checks on MIRA, keyed by `DeclarationId`; the per-unit facts of ADR-0149 come from MIRA | as M4 | +1 000, -1 500 lines |

M1 has four parts. The estimate of its size was too low, because the old answers
disagreed: each place that asked for a type had to be decided, and the owner saw
every program whose verdict changed (see "Programs that change"). With the faults
that were repaired on the way and the files that moved, `src` differs from release
0.8.0 by +34 700 and -19 900 lines.

| part of M1 | content | state |
| --- | --- | --- |
| M1a | node identities, one list of the builtin types, interned types | done |
| M1b | a record for every node of an accepted owner, checked against the forms | done |
| M1c | every rule of the analysis asks the record; the functions that worked a type out again are deleted | done |
| M1d | one record of what every call, constructor and pattern names; the analysis, code generation, the call graph and the editor read it | done |

M2 has six parts (see "M2: MIRA"). `src/mira` has 4 900 lines and 158 tests in
5 700 more, over the estimate because the body also holds the end of every owner
on every path, which M3 lowers and M4 judges.

M3 has five parts (see "M3: from MIRA to the back ends").

In total roughly +23 000 and -31 000 lines. M3 and M4 carry the risk; each is
split into sub-steps by construct (straight-line code, calls, conditionals,
loops, `?`, generics, performances, serialization) so that the parity gate
can run per construct.

## M1: node identities

Step M1 gives the nodes of the AST identities, so that the facts the type
checker records (M1) and the MIRA builder reads (M2) name a node and not a
source span. A span cannot name a node: a node the compiler makes stands at
the span of the node it was made from, which is why the analysis keys its
tables by scope and span today.

**Who owns a node.** The model describes one action at a time: a verb is an
action, and the participants and the steps written in its body belong to it.
MIRA has one body per verb ([R1]), so a node belongs to the declaration it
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
  makes none once it reads MIRA (M3); the analysis makes none after M4.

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

## M1: the type of every node

Today the analysis works out the type of an expression each time a rule asks
for it, in three forms that disagree (a builtin kind, a spelling, a written
type), and the answer depends on when it is asked: on the scopes that are open
and on the type that happens to be expected at that moment. Code generation
then works the types out again. Step M1 replaces this with one record per
node, made once.

**What a node hands over.** An action takes participants and hands a value
to the place it stands in: an argument slot, a binding, a field, an operand.
What the place receives is one of three things: a value of a type, held in
some way; nothing, when the action has no result or no place receives it; or
no control at all, when every path leaves. A record says which.

- [REQ-CG-0050] Every expression and every place of a verb, of a method of a
  `perform` and of a constant that the analysis accepts has exactly one record
  under its owner and its identity (REQ-CG-0048): the type of the value it
  hands to the place it stands in and how that value is held (REQ-CG-0049),
  that it hands over nothing, or that control leaves. The record is made when
  the analysis finishes the node and never changes; every later question about
  the node is answered from it, and no rule works the type out again. A method
  of a `perform` that the program takes from another module is judged with
  that module: the analysis of this program makes no record for its nodes.
- [REQ-CG-0051] A node hands over nothing when its action has no result, or
  when it is an `if` or a `case` whose value no place receives. Control leaves
  a node when it leaves on every path through it. Where control leaves, the
  record keeps the type that the form of the node names, and none when the
  form names none. The place that would receive the value is judged with it
  (REQ-TYPE-0063). No later phase makes a value of it.
- [REQ-CG-0052] A value that an action makes is owned. A value taken out of a
  slot is held the way the slot holds it. That a field of a struct observes is
  said by the declaration of the field, not by the record of a read of it. The
  name of a participant is recorded
  with the type of the participant; the role belongs to the participant and is
  recorded on the node that introduces it: the statement that declares an
  owner, a pattern binding or a `for` binding. A scalar is a value (ADR-0126)
  and is owned.
- [REQ-CG-0085] The result of a verb or a role method that is declared
  `-> abs`, and of `raw_slice`, is a view: the call lends a participant that
  stays with its owner, so its record is observed. A scalar is a value and is
  owned (REQ-CG-0052). An action that only reads the result, such as an `abs`
  field, an `abs` payload or a comparison, has the participant that is lent. A
  place that owns takes no view (REQ-VIEW-0059, REQ-VIEW-0091). Before, the
  record said that the caller owns the result.
- [REQ-CG-0078] The type that a record names is a declaration (REQ-CG-0049). A
  message names it the way the unit that is judged spells it (REQ-TYPE-0026,
  REQ-TYPE-0027), at every depth, and under that spelling the analysis finds its
  declaration. Before, a message said `Page` for the `Page` of another module:
  an `abs left::Page` that was given an owner was `expected abs left::Page,
  found Page`.
- [REQ-CG-0079] A rule asks for the type of a node that the analysis has
  finished, and the record answers. So a read has its record before the value
  that it reads a part of ends, a call before the views that it took end, an
  operator before its number is judged, and the place of an assignment before
  the operator that is applied to it. A numeric literal that no action has given
  a type has no record yet; it answers by its form, an owned `Int` or `f64`.
  The one question that comes before the record is what a participant offers to
  the choice of a signature or to the look-up of a part (REQ-TYPE-0084).
- [REQ-CG-0080] The action that a call names says what the call hands over: the
  result that the verb declares, with the types of the call, the value that an
  action of the language makes, or nothing. The record of the call is that
  answer.
- [REQ-CG-0081] The arms of a conditional are the participants that hand its
  value over, so what the conditional hands over is what its arms that stay do,
  and an `if` and a `case` ask by one rule. The type is the one of the first
  arm. The value is owned when every arm hands over an owned one. When one arm
  only lends its participant, the place has nothing that it could own on every
  path, so the whole is observed (REQ-CG-0085): a place that observes takes it,
  and a place that owns refuses it as it refuses the view alone. The place that
  receives the conditional judges the type and never changes it. An arm that is
  a conditional hands over what its own arms do. A literal without a suffix
  that ends an arm takes the type of the place, when it can (REQ-CG-0055). A
  conditional whose value no place receives, and one with an arm that stays and
  hands nothing over, hands over nothing. Two arms agree when they hand over
  one type (REQ-TYPE-0081), not when their types are spelled alike: a type
  parameter `Page` beside the declared `Page` is `E1025`, and the message names
  the verb that declares the parameter. Before, the spellings were compared, and
  the program failed after the check; and a view that a slot holds, `pages[0]`
  of an `Array[abs Page, 2]`, was `E1025` beside a name, a field, a payload or a
  value that the arm makes.
- [REQ-CG-0082] The record of a node is made from its form and from the records
  of its parts, which the analysis has finished before it, so two nodes of one
  form whose parts have equal records have equal records:

  | Form | What it hands over |
  |---|---|
  | literal with a suffix, `Bool`, `String` or `Buffer` literal | an owned value of the type that it is written with |
  | name | the value of its participant, of its constant, or the `Usize` of a const generic parameter |
  | `!`, a comparison, `&&`, `\|\|` | an owned `Bool` |
  | `-`, `~` | an owned value of the type of the operand |
  | shift | an owned value of the type of the value that is shifted |
  | any other operator | an owned value of the type of the first operand that is no literal without a suffix |
  | cast | a value of the target type |
  | `ref` | what the expression inside it hands over |
  | `?` | the first slot of the type of its operand, held as the slot holds it |
  | struct literal, constructor | an owned value of the type that it names |
  | field | the field of the type of its object, with the type arguments of the object |
  | element | the slot of the array, or a `u8` of a `Buffer` |
  | call | what its action says (REQ-CG-0080) |
  | `if`, `case` | what its arms agree on (REQ-CG-0081) |

  A field and an element of a box are those of its contents (REQ-STD-0020). A
  form whose part hands over nothing hands over nothing (REQ-CG-0057), and one
  that control leaves names the type that this table gives (REQ-CG-0051). A
  place that is written has the record of the read of it.
- [REQ-CG-0083] A place is judged once, as one path from its root. The path
  names one participant, so the state that is asked is the one of the path: a
  field is read while its owner holds that field, whatever other field has
  left, and an owner whose whole value has left holds none. An assignment asks
  the same of the place that it writes, a field or an element at any depth
  (`line.xs[0] = 7;` after `line.note` was handed over). Before, the owner of an
  element had to be whole, and the assignment was `E1005` (GitHub issue #367).
  The parts before
  the last one are recorded and not judged by themselves, and an index in the
  path is visited once, so an owner that it hands over leaves once. A compound
  assignment reads and writes one place, and its statement judges the place
  first, then the value, which the place gives its type, and then the operator
  between the two. Before, the operator was asked first, about a place and a
  value that nobody had judged: `p.n += y;` for a field that only observes, or
  of an owner that has left, was `E1140` and is `E1034` or `E1005`.
- [REQ-CG-0084] What a compound assignment hands to its place is the value that
  its operator makes, and that value has the type of the place (REQ-CG-0082).
  The value that is written after the operator takes part in the operator and
  not in the place, so the operator alone judges it. The count of a shift is a
  number of its own type (ADR-0119), and `s.n <<= c` takes every count that
  `n <<= c` takes: for a binding, a field, an element, a byte of a `Buffer` and
  a field of a `pack`. Before, a field and an element compared the count with
  their own type, and a count of another type was `E1033` or `E1087` there
  (GitHub issue #364).
- [REQ-CG-0055] An unsuffixed integer literal takes the type of the place that
  receives it (ADR-0119) and is `Int` when that place gives none; the action
  that receives the literal makes its record. A place gives the literal a type
  when it has a declared integer type (an owner, a parameter, a field, a
  payload, a constant, the result of a verb), when it is the other operand of
  an operator that takes two operands of one type, when it is the count of a
  shift, which takes the type of the value that is shifted, when it is a cast,
  which gives the literal its target type, and when it is an `if` or a `case`
  that hands a value over, for the literal that ends one of its arms. A literal
  is written as its digits under any number of `-`, and every node of that
  spelling has the record of the literal.
- [REQ-CG-0058] An unsuffixed floating literal takes the floating type that
  the place that receives it gives it and is `f64` when that place gives none;
  the action that receives the literal makes its record. The literal is its
  digits alone: `-1.5` is the operator `-` over an `f64`. The program that the
  analysis returns (REQ-CG-0053) holds the literal with the type it was given,
  as if it were written with that suffix, so code generation makes the
  constant at that type wherever the literal stands. Before, only a binding
  converted the constant: `return 1.5;` in a verb `-> f32`, an argument and an
  assignment passed the check and did not build.
- [REQ-CG-0061] The program that the analysis returns (REQ-CG-0053) holds
  every unsuffixed integer literal with the type that its record names
  (REQ-CG-0055), as it holds a floating literal (REQ-CG-0058): as if it were
  written with that suffix, and without one where the type is `Int`. The place
  that receives the literal said which type it is, so code generation makes the
  constant at that type wherever the literal stands and does not work the type
  out from what is beside it. No verdict depends on this: the suffix is written
  after the program was judged. Before, an arm of a conditional made its
  constant as an `Int`: `erg x: u8 = case c { 0 => w, _ => 2, };` with `w: u8`
  passed the check and did not build, and `erg n: u32 = case c { 0 =>
  4294967295, _ => 1, };` passed the check and aborted at run time.
- [REQ-CG-0062] The read of a constant is a value of the type that the
  constant declares, in every place that receives it. A constant is a value
  and no participant (REQ-OWN-0119 in ADR-0058), and its declaration is the
  place that gave its literal a type, so a place that reads it gives that
  literal none: where the value stands in the place of the name, a literal
  without a suffix is written with the declared type, as the number of a const
  generic parameter is (REQ-CG-0059). The place judges the type of the
  constant with the code it has for an owner of that type. A literal whose
  suffix names another type than the place expects is reported by that
  comparison and not by the range of the type of the place. So `actus check`,
  which reads the value, and `actus test`, which first judges the name, give
  one verdict. A capacity (`Array[u8, LIMIT]`) reads the number and takes a
  constant of every integer type, as before. The sign before a number is a part
  of the literal, and before the name of a constant it is an action on the value
  of the constant: `-K` of an integer type is `0 - K`, so the check judges the two
  in one way. In an unsigned type it is 0 for 0 and `E1138` for any other number, and
  in a signed one it is `E1138` for the smallest number, whose opposite the type does
  not hold (GitHub issue #346). Before, `const K: u8 = 200;` was
  accepted by a `return` in a verb `-> Int` or `-> u16` and rejected in a test
  file, and `const K: f32 = 1.5;` in a field of the type `f32` was `E1033`.
- [REQ-CG-0053] The analysis returns the records together with the program
  whose nodes they name, the one it analysed after its rewrites, so a later
  phase reads the two together. Records kept for an owner that this program
  does not have, or for an owner with another number of nodes, are records of
  another program and are a fault.
- [REQ-CG-0059] The read of a const generic parameter in an instance is the
  number that the instance is given, as a literal of the type that the
  declaration gives the parameter (`N: Usize` is a `Usize`), so the types that
  the analysis found in the written verb hold in every instance of it. Before,
  the number had no type of its own: `erg n = N; return n;` in a verb
  `-> Usize` passed the check and stopped the build with an internal error.
- [REQ-CG-0066] The rules for written numbers judge the written program. An
  instance of an accepted verb is made of the numbers that it is given, and no
  author wrote them at the place where they stand, so a number that does not
  fit is no error of the instance: an operation that overflows, an index past
  the end, a shift count or a cast out of range stops the program when the run
  reaches it, and a branch that the instance never enters is no action. Before,
  `if N > 2 { return (N - 3) as Int; }` passed the check and stopped the build
  of the instance for an array of one element.
- [REQ-CG-0054] The records agree with the forms of the nodes. A node whose
  value an action takes does not hand over nothing: an operand, an argument, a
  field value, a condition, a guard, a subject, an initializer, an assigned
  value, a bound of a range, the collection of a `for`, the index of a place,
  and the value of a `return` (REQ-OWN-0108 in ADR-0152). A view hands
  over the value it observes, so it has the record of the expression inside
  it: that the place only observes the value is the role of the place and is
  not said twice. A cast makes a value: unless control leaves inside it, it
  hands over an owned value of the type it names. A comparison and a `!` make
  an owned `Bool`. An `if` or a `case` that hands over a value is one
  participant for the place that receives it: each arm that stays hands that
  value to the place, so it has the type of the conditional, and the conditional
  is held as the join of its arms says (REQ-CG-0081). An arm that leaves hands the place nothing and is not compared.
  An `if` statement that ends an arm as the value of that arm (REQ-OWN-0111 in
  ADR-0153) is no node with a record: the values of its arms are values of
  the arm it ends, and an `else if` of it hands over the value of the
  conditional, like any arm. A program is judged without its parentheses
  (REQ-PARSE-0006), so they have no record. A place and the value that it
  receives have one type: the value of an owner has the type of the binding,
  each bound of a range that of the numbers the loop counts, and an assigned
  value that of the place it is written to. Two places receive a value of
  another type: a binding that observes the contents of a box (REQ-STD-0020)
  and a packed field, which fits an integer to its width (ADR-0042). The analysis checks the records
  of every program it accepts against these rules in a build with debug
  assertions and stops at a record that breaks one, which is a fault of the
  compiler and never of the program; a test checks the records of every
  program of the repository in every build. An instance of a generic verb
  is checked as every owner is, with one exception that is decided node by
  node (REQ-CG-0057 in ADR-0154): the analysis of the written verb keeps the
  nodes that hand over a value of a type parameter, by their identity, and
  the instance keeps those whose parameter it gives `Void`. Such a node hands
  over nothing in the instance and is no fault of the records. Every other
  node of that instance, every node of an instance that gives no `Void`, and
  every node of an owner that is no instance is held to the rule.
- [REQ-TYPE-0054] An `if` or a `case` whose value a place receives hands that
  value over through every arm that stays: an arm that stays and hands
  nothing over is `E1025` at the conditional. A `case` that ends an arm as the
  value of that arm (REQ-TYPE-0019 in ADR-0090) is received by the same place,
  although it is written as a statement, so the rule holds for it at every
  depth. Before, such a `case` was checked as a statement whose value nobody
  takes: `return case c { true => { case c { true => { note(); }, false => {
  note(); }, }; }, false => { return 2u32; }, };` passed the check, and the
  caller owned a value that no arm handed over (BUG-0286, GitHub issue #223).
  An arm of a `case` that is written as such a conditional without a block,
  `1 => if c { } else { }`, hands nothing over either; it passed the check too
  (GitHub issue #362).
- [REQ-TYPE-0055] An `if` statement that ends an arm as the value of that arm
  (REQ-TYPE-0019 in ADR-0090, REQ-OWN-0111 in ADR-0153) hands one value to
  the place that receives the conditional it ends, so its arms that stay hand
  over values of one type: two arms that stay with values of different types
  are `E1025` at that `if`, at every depth and also for an `else if`, and the
  type of its value is compared with the other arms of the `case` like the
  value of any arm (`E1025` at the `case`). The participants are the place
  that receives and the arms that hand over: the place receives one
  participant, whichever path ran, so every path hands over a participant of
  the same type. An arm that stays and hands nothing over is reported at the
  conditional that receives (REQ-TYPE-0054), an arm that leaves hands
  nothing over and is not compared, and an `if` whose value nobody takes is
  not checked. Before, such an `if` was checked as a statement: `erg n: Int =
  case c { 0 => { if a { "text"; } else { 2; } }, _ => 3, };` passed the
  check.
- [REQ-TYPE-0056] An unsuffixed integer literal that is the value of an arm of
  an `if` or a `case` that a place receives is settled by that place (REQ-CG-0055): a
  literal outside the range of the type of the place is `E1068` at the
  literal. A place that an assignment gives a value, compound or not, is such a
  place, also when an arm takes its value out of a `?` (GitHub issue #338). The
  value of an arm is the one expression the arm is written as,
  the last expression statement of its block, or the value of an arm of an
  `if` statement that ends the block, at every depth. The literal is a value
  and has no role (ADR-0126); the action that receives it gives it its type,
  and a value that the type cannot hold is not handed over. A literal that is
  not the value of an arm, and a literal in a conditional whose value nobody
  takes, is `Int` as before. Before, `erg x: u8 = case c { 0 => { 300; },
  _ => 3, };` and the same literal at the end of an `if` that ends the arm
  passed the check.

  The literal is judged once, where it stands, by the type of the place, also
  where its arm has left before it. Until step M2 a literal that is written as
  the last statement of a block, or that ends an arm of an `if`, was judged as
  an `Int` first, so `erg n: u32 = if k == 1 { 4294967295 } else { 1 };` was
  `E1068` although the place can hold the value, and a program wrote the
  suffix there.
- [REQ-TYPE-0059] A `case` that hands over a value has the type that its arms
  agree on, like an `if`, and the place that receives it judges that type as
  it judges the type of every expression. A place reports its own code, the
  one that it reports for a value written there without a conditional, and an
  `if` and a `case` report alike:

  | Place that receives the conditional | Code |
  |---|---|
  | typed binding (`erg n: u8 = …`), assignment to an owner | `E1027` |
  | `return` | `E1026` |
  | argument of a verb | `E1025`; `E1016` for a participant without its role |
  | field, given in a literal (`Holder { n: … }`) or assigned (`h.n = …`) | `E1033` |
  | payload of a constructor (`Option[u8].Some(…)`) | `E1043` |
  | element of an array that is assigned (`cells[0] = …`) | `E1087` |
  | operand of an operator | `E1140` for two integer types, `E1025` otherwise |

  Arms that differ among themselves are `E1025` at the conditional, whatever
  place receives it. The participants are the arms, which hand a value over, and the
  place, which receives one: the arms settle among themselves which type they
  hand over (`E1025` at the `case` when they differ), and the place then
  checks that it can receive a participant of that type. The type of the
  place still settles an unsuffixed integer literal of an arm (REQ-TYPE-0056)
  and the instance of a generic type that an arm does not spell out. Before,
  a `case` took the type of the place that received it whatever its arms
  held: `erg n: Int = case c { 0 => "t", _ => "u", };` passed the check, and
  so did the same `case` as an assigned value, an argument, a returned value,
  a field value and a payload.
  A `return` in a verb that returns a `Result` judges the `case` in the same
  way: an arm may be the binding of a pattern, a block that ends with a
  binding, or an arm that leaves with `break` or a `loop`. Until 2026-12-24 it
  judged the arms one by one, and such an arm was `E1026` with a message that
  named the same type twice.
  A read of a conditional is no exception (GitHub issue #294): `(if a { s } else { q }).n`
  observes the one participant that the arms choose, so `s` and `q` have one
  type, and arms of the structs `S` and `Q` are `E1025` although both have a
  field `n: Int`. The read belongs to the arms (REQ-CG-0036), what they choose
  is still settled among them. Until 2026-12-24 only the fields were compared,
  while the same conditional was `E1025` once it was bound first, and once the
  index of an element acted.
- [REQ-TYPE-0060] The expression that ends a block arm of a `case` that a
  place receives is the value of that arm also when it is written with a `;`
  (REQ-TYPE-0019 in ADR-0090), so its type is compared with the other arms
  like the value of an arm that is one expression: `E1025` at the `case`.
  Where nobody takes the value of the `case`, an expression with a `;` is a
  statement of its arm and is not compared. An arm that is one expression is
  compared there too when it hands a value over; the call of a verb that hands
  nothing over, written with `-> Void` or without a result (ADR-0154), is an
  action beside any other arm. Until 2026-12-25 the one written with `-> Void`
  was `E1025` beside a value. Before, only the `if` that
  ends an arm was compared (REQ-TYPE-0055): `erg n: Int = case c { 0 => {
  "t"; }, _ => 3, };` passed the check.
- [REQ-TYPE-0061] The type that an arm hands over is the type of the first
  expression through which it hands a value over: where the arm ends with an
  `if` statement (REQ-OWN-0111 in ADR-0153), an arm of that `if` that stays.
  So a `case` without a declared type whose only arm that stays ends with
  such an `if` gives the binding it initializes the type of that `if`.
  Before, the binding had no type: `erg x = case c { 0 => { if a { 7; } else
  { 2; } }, _ => { return 0; }, }; return x + 1;` was `E1025` for the
  operands of `+`. A type parameter is inferred from the same type, and an arm
  stays or leaves by what its statements do on every path (REQ-OWN-0097), not by
  the last of them: `loop { }`, a nested block and an earlier `return` leave too
  (GitHub issues #296 and #297).
- [REQ-TYPE-0067] A `case` whose arms are all blocks has the type that they
  agree on (REQ-TYPE-0059) for everyone who receives its value, also for an
  action of the language that asks for one of its own types, such as
  `println(string: …)`, `Buffer[…]` or `buffer_length`. What the arms hand over
  does not depend on how they are written. Before, `erg s = case c { 0 => {
  "a"; }, _ => { "b"; }, }; println(string: abs s);` was `E1021`, although the
  same `s` was a `String` for a verb that takes one.
- [REQ-TYPE-0068] A contextual `Ok` or `Err` that is the value of an arm of an
  `if` that ends an arm of a `case` (REQ-TYPE-0055) is a value of the type
  that the place declares, in every place that receives the `case`: a
  `return`, an owner, an assignment and a field. The place says which `Result`
  it receives, and every path of the `case` hands it one. Before, the `return`
  alone did not follow the `if`: `return case c { 0 => { if a { Ok(2); } else
  { Err("a"); } }, _ => Err("x"), };` was `E1026`. `Option` and an enum of a
  program write their type in the constructor (`Option[Int].Some(2)`) and were
  accepted in every place.
- [REQ-TYPE-0062] The arms of a `case` that ends a valued arm (REQ-TYPE-0054)
  hand their values to the place that receives the outer conditional, at
  every depth, so the call of a verb that returns nothing is no arm of it:
  `E1141` at the call, as in a `case` that is written in the place itself
  (REQ-OWN-0108 in ADR-0152). Before, the call was checked as a statement:
  `erg x: Int = case c { 0 => { case c { 1 => note(), _ => 4, }; }, _ => 3,
  };` passed the check.
- [REQ-TYPE-0063] The position that receives a value gives it its type. The
  participants are the operand, which hands a value over, and the position,
  which receives it. A conditional that is the operand of a cast, of an
  index, of `?` or of a buffer length, a condition, or the subject of a
  `case` is received by that position: the position names no type for an
  arm, and the place that receives the expression around the position
  receives another value, so the type of that place is not expected of the
  arms. The arms agree among themselves (REQ-TYPE-0059), an unsuffixed
  integer literal of an arm is `Int`, and the position judges the type they
  agree on. An operand of an operator that computes a value of the type of
  its operands, and what a view is taken of, has the type expected of that
  expression, so the arms of a conditional that stands there take it. An
  operand that leaves on every path hands nothing over, so the position
  receives nothing (REQ-CG-0051): such an operand keeps the type expected of the
  expression around it. A place receives of an arm its value alone, so a
  statement before that value has the type that its own position gives it
  (GitHub issue #286): `println(int: if a { w } else { 7 });` in an arm of a `u8` value
  prints an `Int`, as it does outside the arm.
  Before, the type of the outer place reached the arms of every operand:
  `erg x: u32 = ((case n { 0 => p, _ => 2, }) as u16) as u32;` with
  `p: Int` was `E1025`.
- [REQ-TYPE-0081] A place that has a type receives a value of that type: the
  same declaration and, for each slot of it, the same type held the same way.
  `Option[Page]` holds a page and `Option[abs Page]` observes one, so a place of
  the one receives no value of the other, at any depth: the holder would release
  a page that another participant owns, or nobody would release it. A type
  parameter is a declaration of its own, whatever its name is: `Page` in `verb
  store[Page](dat x: Page)` is no struct `Page`, and `x.n` reads no field of one
  (`E1031`). A capacity is the number that it counts, so `Box[016]` is `Box[16]`
  for a declaration, an argument and a receiver. How the value itself is held is
  no part of its type, and the role of the place judges it (REQ-OWN-0127 in
  ADR-0046). Before, an assignment to a name and the payload of `return f()?;`
  compared the declarations alone (GitHub issue #323).
- [REQ-TYPE-0085] An action that asks a participant, a `case`, a condition, a
  guard, an operator, a cast or a `?`, judges it by the type that the participant
  has where it stands, and by nothing that it was made from. `f()?` is the payload
  and no longer the `Result` that `f` returns, so for a payload that is an array the
  patterns `Result.Ok(_)` and `Result.Err(_)` name no variant of it (`E1045`).
  Before, a binding of such a payload was matched as the `Result`; the program
  passed the check and did not build (GitHub issue #328). A type parameter with the
  name of an enum has no variants (REQ-TYPE-0081): its patterns and its comparison
  with `==` are rejected, as those of any other type parameter are.
- [REQ-TYPE-0087] A payload slot takes a participant of its type (REQ-TYPE-0081)
  as the slot is declared, and one rule holds for the slots of every enum,
  `Option` and `Result` included, at any depth. A slot that owns takes an owner,
  so what is only observed, like an element of `Array[abs Page, 2]`, does not fill
  it. A slot with `abs` observes a participant that another owner keeps: a name, a
  field, a payload, an element or the `abs` result of a verb. So in a `case abs o`
  with the payload `v`, `Hold.Full(Ok(v))` fills a payload of the type
  `Result[abs Page, E]` as `Result[abs Page, E].Ok(v)` does. A literal without a
  suffix, an integer or a float, takes the type of the payload, the field or the
  element that receives it (REQ-CG-0055, REQ-CG-0058): before, `Option[f32].Some(1.5)`
  was `E1043` and `Ratio { x: 1.5, }` was `E1033`, while the same literal in an arm
  of an `if` in that place was an `f32`.
- [REQ-TYPE-0077] A condition, an operand of an operator and the value that a
  compound assignment writes after its operator, whose every arm leaves hands
  nothing over (REQ-OWN-0097). No participant and no value arrives at the
  position, so there is nothing whose type could be wrong, and the position judges
  none. An operator of two operands judges the other one, as if a value that the
  operator takes stood beside it: `(if c { return 1; } else { return 2; }) + n`
  asks that `n` is an integer, and a number whose type nothing names is an `Int`.
  A place that gives the number of an operator its type gives it here too: with
  `erg r: u8`, `n` is a `u8`. Where neither operand arrives the operator judges
  nothing. What stands before the operand was evaluated and is released on the
  way out, once; what stands after it is not evaluated (GitHub issue #379). Before, such a condition was `E1063` and such an operand of
  `!`, `-%` and `~` was `E1025`, with the type of the place around the expression or
  with none (GitHub issues #339 and #341). A compound assignment of an `Int`
  binding was `E1025` too, and the same one of a `u8` was accepted (GitHub issue
  #368). An arm that stays hands its value over,
  and the position judges its type.
- [REQ-TYPE-0079] A value that is written before a `?` or before an arm that
  leaves, and a conditional with a `?` in an arm, is a step of its own
  (REQ-CLEAN-0042, REQ-CLEAN-0047): the statement reads it where the program
  wrote it. The step is no participant that the program names, and it changes
  nothing about the position: a number in it without a suffix takes the type
  that the place which receives the expression has, through the operators around
  the step, as it does when no part of the expression can leave. The place is a
  binding with a type, the place of an assignment, a field, a payload, a
  parameter, the result of the verb, a range that counts with a declared type,
  or the value of an arm. A number that the place cannot hold is `E1068`.
  A value that has a type of its own keeps it, such as a box whose contents the
  place observes (REQ-STD-0020), and the place judges it.
  `Ok` and `Err` written without their type (REQ-TYPE-0015) take the type of the
  same place: in `Two { r: Ok(3), b: p(x: 1)?, }` the field `r` says which
  `Result` the value is, and the `?` in the field after it changes nothing about
  that. For an argument the place is the parameter of the callee that the call
  takes, a verb, a role method or the instance of a generic verb, whose types may
  follow from another argument, also from one that is a step of its own. Before,
  such a constructor was `E1067`, while the same one without the `?` was accepted.
  Before, `z = z + if c { p(x: 1)? } else { 3 };` with a `z` of type `u8`, and
  the same with an `if` in the arm of an `if`, were `E1025` (GitHub issue #350).
- [REQ-TYPE-0064] An unsuffixed floating literal that is the value of an arm
  of an `if` or a `case` that a place receives is settled by that place, like
  an integer literal (REQ-TYPE-0056): it takes the floating type `f32` or
  `f64` that the place declares, whether the arm is one expression, a block or
  an `if` that ends a block, at every depth. The literal is a value and has no
  role (ADR-0126); the place that receives it says which type it holds, and an
  arm that hands over a value of a declared type beside it hands over the same
  type. A suffixed literal has the type of its suffix, and a place that names
  no type leaves the literal an `f64`. Before, the arms of an `if` were `f64`
  whatever the place declared, and `erg f: f32 = case k { 0 => 1.5, _ => 2.5,
  };` passed the check and did not build.

The default value of a pack field is judged as a value of the field
(REQ-TYPE-0076 in ADR-0042), but it hands nothing over: the records of its
nodes serve its own judgement (REQ-CG-0079) and the program keeps none.
REQ-CG-0050 is extended to packs when GitHub issue #218 is done.

A builtin of a name that the list of builtin types does not have names no
declaration (REQ-CG-0049), like a name that no declaration has: no type is
interned from it, a record that holds one is a fault, and a package interface
does not name it. The analysis and the lowering make a builtin type only of a
name of that list, and the compiler checks it: the constructor of a builtin
type (`TypeName::builtin`) asserts in builds with debug assertions that the
name is one of the list, so every test program of the repository checks the
rule wherever a builtin type is made. Two places make the type of a value
from the name of its type: the value of an operator, wherever its type is asked (an argument of a
generic call, a binding without a written type, an arm of an `if` or a
`case`), and the copy of a value. There a name of the list is the builtin type
of that name, and any other name is the type of the operand, with the identity
the operand gives it: a number of a `Numeric` type parameter is a value of the
parameter, and an operator over a participant of a declared type is reported
with that type.
Where a type is read back from a spelling and nothing has resolved one of its
names, the name is builtin by the same list.

### How a record is made and who reads it

The analysis judges the actions of an owner in the order in which they happen,
and an action judges its participants before itself. A node has its record when
its own judgement ends:

- a call has the answer of the action that it names (REQ-CG-0080);
- an `if` and a `case` have the join of their arms (REQ-CG-0081);
- a literal without a suffix has the type that the action which receives it
  gives (REQ-CG-0055, REQ-CG-0058);
- every other form is made from the records of its parts by the table of
  REQ-CG-0082.

A rule that needs the type of a node asks the record (REQ-CG-0079). It compares
types in one of three ways. An operator, a pattern and the join of the arms ask
for one type, whoever holds the values. The slots of a type are compared with
how each of them is held, because `Option[Page]` releases a page and
`Option[abs Page]` does not. The place that receives a value then asks by its
role how the value itself is held (REQ-TYPE-0081, REQ-OWN-0127). No rule
compares two types by their text. The text of a type is made in one way, for a
message and as the key of a table of declarations.

What the analysis keeps about a node between two rules it keeps under the
identity of the node and for the owner that it judges, so the finding about a
node of one verb is never the answer for a node of another.

One question comes before the record. A generic call, a call of a role method
and a part of a place choose what they act on by the type of a participant that
is not judged yet, and the choice says how that participant is judged. The
answer is the offer of the participant (REQ-TYPE-0084 in ADR-0068). **An offer is
a typing before the judgement.** It is kept small on purpose: it has the rule of
each form from the same function that makes the records, it takes the types from
declarations, it chooses a signature and decides nothing else, and a build with
debug assertions stops where an offer and the later record of its node disagree.

Before this step the analysis had three answers to the question which type an
expression has: a kind, a text and a written type. They disagreed with each
other and with themselves at another moment, and the classes "types computed
twice" and "types as strings" of the context above come from that.

### Decisions of the owner in this step

Decided with the owner on 2026-12-21, as part of this step:

- One list names the builtin types, and a written name resolves by it.
  Before, `f32`, `f64`, `Void`, `Region`, `Map`, the volatile addresses,
  `SerializationError` and the integers of a width other than 8, 16, 32 and 64
  were builtin where the compiler made the type and unknown where a program
  wrote it. A package interface with such a type was refused for that reason
  alone and is now accepted.
- Three things follow from the one list and are accepted. A drop contract for
  a type of the language is `E1169` by any of its names (REQ-CLEAN-0094). A
  diagnostic prints `builtin::<name>` for every name of the list. A bare
  `return;` in a verb that returns a value is `E1028` for every type of the
  result (REQ-OWN-0106 in ADR-0152, BUG-0283, GitHub issue #219): the one list
  made the old rule uneven, and the rule is now one definition.
- `size_of` and `align_of` have the type `u64`, which is the type the analysis
  records for them. The kind `Int` that one of the three old forms of the type
  gives them is removed together with those forms.

Decided with the owner on 2026-12-22, as part of this step:

- A `return` hands a value to the caller and names it, and the bare `return;`
  leaves the language (ADR-0152). A verb that declares no result, or `Void`,
  has no `return` and ends at the end of its body: every `return` in it is
  `E1172`, in the entry point too (REQ-OWN-0107, BUG-0284, BUG-0286, GitHub
  issue #220). In a verb that returns a value, `return;` is `E1028`
  (REQ-OWN-0108, BUG-0283). `verb main() { return 3; }` built and ended the
  process with the status 3, and is rejected.
- A region whose element has no fixed size stays rejected (`E1088`) where it
  is written in a generic declaration and in a type argument (REQ-TYPE-0048 in
  ADR-0074).
- The program of GitHub issue #222 is accepted (BUG-0285, REQ-TYPE-0047 in
  ADR-0068). It ended the compiler. A binding without a written type that
  holds the value of an operator over a number of a type parameter is a value
  of that parameter.
- On a program that is rejected already, a fault in how a type is written is
  reported before the fault that the type has no fixed size (`E1088`): a wrong
  number of type arguments (`E1053`) and a target that is not `meta volatile`
  (`E1134`) come first (REQ-TYPE-0052 in ADR-0074).
- The constructor of a builtin type refuses a name that the one list does not
  have, in builds with debug assertions (REQ-CG-0049).
- A participant that is handed over or released on one path of an `if` or a
  `case` and still held where another path ends is released there, as the
  explicit form with `drop` says (ADR-0153, REQ-OWN-0109 to REQ-OWN-0117).
  Such a program was `E1061`. A later use is `E1173`, and `--strict` asks for
  the explicit form with `E1820`.
- An `ins` loan that an arm of a conditional yields is judged as the loan
  written alone (REQ-VIEW-0056 in ADR-0020, BUG-0287, GitHub issue #228), and
  a conditional that is the value of an arm yields the value of its own arms
  (REQ-OWN-0017 in ADR-0016). `return case flag { true => q, false => q, };`
  with `q` lent was accepted and the buffer was released twice; it is `E1082`.
- A conditional that stands as an operand has its value used, whatever
  statement holds it (REQ-OWN-0017 in ADR-0016, REQ-TYPE-0019 in ADR-0090,
  BUG-0287): the condition of an `if` or of an `else if`, the subject of a
  `case`, an index, an operand of an operator, and a field or a payload of a
  value that an expression statement builds.
  `if (Box2 { h: case k { 1 => p, _ => mk(n: 5), }, n: 1, }).n == 1 { }` was
  accepted and released `p` twice; `p` is handed over there, and a later use
  of it is rejected. An arm of such a conditional that yields no value is
  `E1025`, and a result that must be used is used there (no `E1120`).

## M1: the callee of every call and the variant of every constructor

A verb is an action. Which action a call performs is one question, and the
answer is a body: the one that is written, or made, for that verb. The body
and the call that reaches it therefore share one identity.

- [REQ-CG-0089] A body and the callee that reaches it have one identity. It is
  the declaration of the verb, with its type arguments when the verb is an
  instance of a generic one, or the method of a role together with the type
  that performs it. A verb that the compiler makes for a serialization contract
  has the identity of a verb of its name in the module of the contract, and an
  instance has the identity of the verb it is made from. `Drop` is a role of the
  language: no declaration gives it, and it is not a type.

`CallableId` in `src/semantic/resolutions` is this identity. It holds no
spelling, so two units that reach one body by two paths or under two names give
it one identity, and two contracts with one name in two modules have verbs with
two. The walks over the bodies of a program (effects, `meta realtime`,
`meta bounded`, the reentry of drop contracts, endless instances) read it. A
`perform` names its role by `RoleId`: the declaration of the role, or `Drop`.

The analysis decides what a call performs once, and writes it down:

- [REQ-CG-0090] Every call in the body of an owner that the analysis judged has
  one record of what it names and of the parameter that each argument stands
  for. The analysis makes it when it has bound the arguments, before it judges
  them, and never changes it.
- [REQ-CG-0091] The record names a verb by its declaration and type arguments; a
  method that a type performs by role, method and type; a method of the role
  that bounds a type parameter; a method of a dynamic participant; or an action
  of the language with the type that it is given. It never holds a spelling that
  depends on the unit.
- [REQ-CG-0092] Every constructor and every pattern of a variant has one record
  of the enum, of the variant by its place in the declaration, and of the slot
  that each argument or sub-pattern stands for. The place is not the tag.
- [REQ-CG-0093] In an accepted program no such node is without its record, no
  other node has one, and everything a record names exists. What the callee
  declares agrees with what the node hands over, or, where control leaves, with
  the type that its form names. An instance of a generic verb names no method of
  a bound. Anything else is a fault of the compiler, and a build with debug
  assertions stops at it.
- [REQ-CG-0094] The role of an argument is the role of the parameter that it
  stands for. The program that code generation lowers holds each role that the
  analysis inferred.
- [REQ-CG-0095] After the analysis has resolved a call, no phase decides by a name
  which callable it means. A call that was not resolved has no callee; a
  diagnostic may then list the declarations of its name.
- [REQ-CG-0096] A body that is judged again takes from its first judgement, node
  by node, what each call and each constructor names. An instance substitutes its
  type arguments, and resolves the method of a bound for the type that is given,
  through a box to its contents.

The records lie in `ProgramResolutions`, beside the types of the nodes and in
the same form: one list for each body, by `NodeId`. `Callee` has a variant for
each of the five ways to be called, and `DeclaredCallees::signature_of` gives
the parameters and the result of each. A participant that acts is an argument
like any other: the call names its method, and the record says which argument
stands for `self`. `resolution_faults` is the gate of REQ-CG-0093 and runs with
the gate of the types.

One search finds the callee of a call by its form: `resolve_callee`. A call that
names its receiver takes the method that the type of the receiver has, whatever else
has the name; any other call takes the action of the language or the verb of the
name. The judgement asks it, and so does a question about the type of a call that is
not judged yet, so an offer (REQ-TYPE-0084) and the record name one callee; a build
with debug assertions compares them. Every later question of the analysis reads the
record: the origin of a view, the arena that a value lies in, whether a value is
new, what a guard changes and whether a body calls itself. An argument that the
callee refuses is reported with what the callee declares for it, and the fix that
the editor and `actus fix` offer writes that (REQ-CG-0095).

A body is judged more than once: the unit of a module alone and then beside the
types of every unit, a unit when it is lowered, and an instance of a generic verb.
Later judgements have more in view. The program that imports a module can perform a
role of its own for a type of the module, with a method that has the name of a verb
of the module; a call in the module still names that verb. So the first judgement
decides. `Analysis::judged_bodies` gives what the calls and the variants of each
body name, under the identity that the body has as it is written and the node, and
every later judgement of the body takes it. A build with debug assertions stops
where a later judgement names something else. The records also say which instances a
build has: those that the bodies without type parameters call, and from each of them
those that its body calls (REQ-CG-0035). The lowering reads from them which payload
slot an argument or a sub-pattern stands for (REQ-CG-0057 in ADR-0154).

The lowering of a unit keeps what it needs of a callee in one table by `CallableId`:
the symbol, what the call gives back and how each parameter takes its argument
(`LoweredCallees`). A verb, a verb of another unit, a C function and a method that a
type performs lie in it side by side, so the lowering of a call reads the record and
looks up one entry. A call without a record, or one whose callee the unit does not
declare, is a fault of the compiler and is reported as one; the lowering never goes on
with a callee of the same name.

## M2: MIRA

MIRA is the sequence of actions that a sentence means. The source keeps the sentence;
a body of MIRA keeps who takes part in each action, in which role, and which action
comes next. `src/mira` holds the model, the rules that every body keeps and the text
of a body. The module depends on `ast` and `semantic` and on no back end.

| part of M2 | content | state |
| --- | --- | --- |
| M2a | the model, the rules of a body, its text | done |
| M2b | straight-line code: bindings, operators, fields, constructors, `return` | done |
| M2c | calls: verbs, methods, `dynamic`, C functions, actions of the language | done |
| M2d | `if`, `case`, loops, `&&` and `\|\|`, `?`, `break`, `continue` | done |
| M2e | the ends of owners on every path, and how long a temporary stays | done |
| M2f | the gate on every corpus and on every instance, the last debt of M1 | done |

In M2 bodies are built and checked, and programs are still lowered from the AST.

### What a body holds

- [REQ-CG-0097] A body belongs to one callable and has its identity (REQ-CG-0089).
  Its actions name only participants and blocks of the body itself, and control
  begins in its first block.
- [REQ-CG-0098] Every participant of a body is a local with a type, a role and the
  place in the source that it comes from. It is a parameter, a binding, the one
  result of the body, or a temporary that holds the value of an expression. An
  owner, a view and a loan have a role. A scalar, a `String` (REQ-COPY-0034) and a value
  of a type parameter that only a number is given for (REQ-COPY-0032) are values and
  have none, unless they are lent (`ins`). A participant of the type `Void`,
  which only the instance of a generic verb has, is a value without bytes (REQ-CG-0057 in
  ADR-0154): a body writes `nothing: Void` where it is made, and no call, payload or `?`
  gives one. A temporary has no name, so no made name reaches a reader.
- [REQ-CG-0099] Every operand says how its participant takes part: a value is read,
  and any other participant is handed over, observed or lent. An enum without a payload
  may also be read (REQ-CG-0116). What a place only
  observes is neither handed over nor lent, and what it is only lent is not handed
  over; this holds for every part of it too, whatever the slot of the part owns. An
  argument takes part as the role of its parameter says, and a value has
  the type of the place that takes it.
- [REQ-CG-0100] A block is a list of actions that happen one after another and ends
  with exactly one terminator, which names the blocks that control can go on in. Every
  block is reached from the first one, and a choice over an enum has at most one arm
  for a variant. `&&` and `||` are choices and no operators, because their second side
  is evaluated on one path only.
- [REQ-CG-0101] Every action keeps the span of the construct it comes from and its
  origin: written, or meant by a `?`, by a choice, by a loop or by the end of a scope.
  Both lie in the callable.
- [REQ-CG-0102] A body that breaks a rule of this section is a fault of the compiler
  and never of the program. The faults of a body are listed in the order of the body,
  each with the action it stands at, so the list is the same in every run.
- [REQ-CG-0103] A local takes part only where it has storage, and an action needs a
  value only where every path to it has given one. Where paths meet, a local has
  storage on all of them or on none. A participant that was handed over or ended holds
  no value, and neither does a part that left its owner. A payload slot takes part only
  where a `switch` has said that the enum holds its variant. Where the body returns, its result holds a value and only what the caller
  holds still has storage.
- [REQ-CG-0104] A body has one text, which holds no address, no number of a run and no
  made name of a participant.

### How a body is made

- [REQ-CG-0105] A body is made from the program that the analysis returns and from the
  records of its nodes (REQ-CG-0053): the type of a value, how a place takes it and
  the variant that a constructor names are read and never worked out again. A place
  that owns is handed its value, a place that observes gets a view, and a scalar is
  read. What a place observes and an action makes has an owner of its own, a temporary
  (REQ-CG-0113). The body of an accepted program keeps every rule of a body.
- [REQ-CG-0114] Every callable that the analysis judges has a body. A build of the
  compiler with debug assertions makes the bodies of each program that it accepts and of
  each program that it lowers, with the instances of its generic verbs, and stops at a
  body that breaks a rule or that misses a record. The message names the callable, the
  rule and the place. So every program that a test of the repository checks, builds or
  runs with the command line proves its bodies.
- [REQ-CG-0106] The parts of an action are evaluated in the order they are written,
  each once, and all of them before the action. A part that reads a value of a place
  stays a read of the place only while no later part can change the place or take its
  participant over, on any path and in any form, and an element is read before a
  later part that can stop the program. Otherwise the value is settled first, in a
  temporary. What a field or a payload takes over is settled in the same way. A participant
  that an argument names waits for the action (REQ-CG-0039 in ADR-0133): only the numbers of
  the elements on the way to it are evaluated in its turn, and the call takes what the later
  parts left. An arena that a later part changes may leave nothing of the values that
  lie in it, so a part that reads one of them, or takes it over, is settled before. The
  first part of a compound assignment is what it changes, so `number += grow(number: ins
  number)` adds to the number that was there before the call. A plain assignment reads
  nothing from its target; the numbers of the elements on the way to it are evaluated
  first, and an element that is not there stops the program when the value is ready.
- [REQ-CG-0116] An enum in which no variant has a payload is one word. Where a comparison
  reads it, or an argument names it, it is read in its turn if a later part may change
  it (REQ-CG-0071 and the table in ADR-0133), and the action takes what was read. The
  participant stays where it is; when the argument hands it over, it leaves when the
  call acts. What was read owns nothing, so nothing of it is released. An argument that names
  an enum with a drop contract is not read: it waits for the call like any participant, and
  its value is released once. No other participant is read.
- [REQ-CG-0107] A call performs its callee when every participant is ready. They are
  evaluated in the order in which they are written, and take part in the order in
  which the callee declares its parameters (REQ-CG-0090). Each one has the role and
  the type that the callee declares. Where a box is given for a parameter of the type
  of its contents, the contents take part (REQ-STD-0020). Only a `dynamic`
  participant has a type of its own, one that performs the role of the parameter. An
  action of the language that takes values of several types observes a value that is
  no scalar, unless the action names another role. What the callee gives lies at the
  place that takes it, or in a temporary when nothing takes it. `drop(value)` calls
  nothing: it is the end of the value.

- [REQ-CG-0108] An `if` is a choice: its condition is evaluated, and the arm that is
  taken is the only one that acts. What the condition made has ended where an arm
  begins. `&&` and `||` evaluate their second side only where the first one does not
  decide, in a condition and as a value, and `!` exchanges the two ways. Each arm
  puts its value at the place that takes the choice, and the paths that stay meet
  behind it. An arm of a choice that is returned leaves the body by itself. A place
  that observes a choice observes what its arms name; what its arms make has one
  owner, a temporary that lives as long as the place. Where nothing takes the value of
  a choice, what its arms name stays where it is; only the arm of an `if` that is the
  value of an arm hands over what the body owns, and it ends there (REQ-CLEAN-0098); what is
  only lent or observed stays with its owner. Where control leaves on every path through a part of an action, the parts before it are evaluated and the action
  never happens.
- [REQ-CG-0109] A `case` evaluates its subject once and goes on in the first arm that
  matches it. An enum is asked for its variant once; a number is compared with one
  pattern after another. The guard of an arm only observes the payload, and the arm
  takes the payload when the guard holds: a `case dat` hands its subject over, and any
  other `case` observes it. What the pattern of a `case dat` names comes first. A slot
  that it names `_` and whose end acts is then a participant without a name, and so is
  the whole subject in an arm that names no variant, or where a drop contract ends the
  subject as one value. On every path that leaves the arm these end before the named
  ones and before what the block of the arm declares (REQ-CLEAN-0001). Where the guard
  does not hold, the next arm that matches follows. What is known of the subject is not
  asked again, so only the guard of a `_` leads to another question.
- [REQ-CG-0110] A loop comes back to its turn, and `break` and `continue` end the
  storage of every scope of the turn that they leave. A `for` over a range evaluates
  `start` and then `end`, each once, and its turns go on while the number is below
  `end`. A `for` over an array reads only how many elements there are. The next number
  is made only when it is a number of the loop, or the end of the range: a body that
  gives the index another value ends the loop where no number of the loop follows that
  value, and the index never leaves its type.
- [REQ-CG-0111] A `?` asks an outcome once. Its `Ok` is taken out and goes on into the
  place that takes the `?`. On the path of its `Err` the caller is given an outcome of
  its own type with the same `Err`, every scope ends, and the body returns. `return e?;`
  hands the `Ok` on in an `Ok` of the verb (REQ-OWN-0121).

### How owners end

The verb holds an owner until it hands it over or the owner ends. What is there
at a point of a body follows from the actions on the paths that lead there, so the
builder reads no exit list: it says where storage ends and where a place takes
another value, and a walk over the finished graph says what is still there. The
exit lists of the analysis (ADR-0125) say the same in the order of the source, and
step M4 removes them.

- [REQ-CG-0112] An owner that still holds something ends where its storage ends,
  where its place takes another value, and where the body returns. Every such end is
  an action `end` of the body, directly before that point, and the last participant
  that came ends first. The end of a whole value is one action: its drop contract runs,
  and then its parts end. Where parts have left, each part that is still there ends by
  itself, the one that is declared last first. An `end` stands only for a value whose
  end acts: it owns storage of the language, a drop contract is performed for its type,
  or a part that it owns has such an end; a value of a type parameter is judged as one.
  Where paths meet, they agree on what is left, so no flag says at run time whether an
  end acts (REQ-CLEAN-0024). A view has nothing to end, so a path that makes one and a
  path that does not agree. Storage of an owner that still holds something never ends,
  and nothing is put over it: a body that does so is a fault of the compiler. A place
  that takes another value gets it when the value is ready and the old one has ended
  (REQ-CLEAN-0036), so the new value waits in a temporary. What was lent is whole again
  where the body returns.
- [REQ-CG-0115] A part of the contents of a box may leave the box and come back
  (REQ-STD-0023 in ADR-0147). A box that lacks a part has no end as one value: what is
  still in it ends, the part that is declared last first, and then the action `free`
  releases its block. `free` stands only where a part has left the box and nothing that
  has to end is in it. The contents never leave as a whole (REQ-STD-0021), and no element
  of an array leaves alone (REQ-CLEAN-0039).
- [REQ-CG-0113] A temporary stays until the action that takes it has acted, and what
  it still holds ends there, the last one that was made first (REQ-CLEAN-0040,
  REQ-CLEAN-0101). A scalar or an owner that is read out of a value which nothing
  else holds is settled first, and the rest of the value ends with the read, before the
  next part of the action is evaluated (REQ-CLEAN-0090). Where nothing takes that part,
  none is taken out, and the value ends whole. Two temporaries stay longer,
  because a view goes on observing them: what an `abs` binding observes stays as long as
  the binding (REQ-CLEAN-0082), and what a slot of a new value observes stays until the
  turn of the innermost loop ends, or the body (REQ-CLEAN-0093). The storage of the last
  one is there from the beginning of that turn or body, so every path has it.

**A view needs no action of its own.** [R4] planned `Freeze` and `Thaw` of an owner for
a view that stays longer than a call. An operand `observe` names the owner at the
action where the view begins, and the storage of the view says where it ends. Two
more statements would say the same a second time, and the two could disagree. The
frozen state of an owner is a fact that a walk over the body derives (step M4), like
what the owner still holds.

**An action that cannot act has no edge.** [R5] planned a terminator `Trap`. An
operator without a number for its operands, an element that is not there and a
division by zero stop the program inside the action (ADR-0115): nothing is released
and no other action follows, so there is no path to describe. The action stays one
statement, and no terminator `Trap` exists.

**Constructors and operators are statements, calls are terminators.** A constructor
makes a value of its operands and always goes on. A call performs another body or an
action of the language, and what comes after it is a block of its own.

## M3: from MIRA to the back ends

`src/codegen/shared_lowering/bodies` makes the functions of a unit from its bodies. A
body already says what happens, in which order, and who takes part in which role, so
the lowering decides none of it. It answers two questions only: where the value of
each participant lies, and which instructions perform an action there.

| part | content | state |
| --- | --- | --- |
| M3a | scalars and `String`: operators, casts, choices, loops, calls, words that are lent, the console | done |
| M3b | structs, packs, enums, arrays, views and large values, handed over and given back in every role | done |
| M3c | the end of owners: drop contracts, `Boxed`, `Buffer`, `Region`, `Arena` | done |
| M3d | dynamic participants, C functions, modules, serialization and instances of generic verbs; every native test passes through MIRA on both back ends | done |
| M3e | the speed of the compiler and of its programs is compared, the lowering of MIRA becomes the only one, the other one is deleted | done |

Until M3e both lowerings were there, and a debug build of the compiler took the one that
the environment asked for. It never went back to the other one by itself, so a program
that ran was made in one way, and the two could be compared. Since M3e the lowering of
MIRA is the only one. Four rules described how the other one worked and are retired:
REQ-CG-0008, REQ-CG-0028, REQ-CG-0042 and REQ-CLEAN-0076, each with the rule that
replaces it beside it in its ADR.

- [REQ-CG-0117] Every body becomes one function, and every action of it the
  instructions that perform it, in the order of the body. Blocks that one way joins are
  one block. An action that stops the program says the place of the construct that it
  comes from (REQ-CG-0101), which is the operator and not the statement around it.
- [REQ-CG-0118] A scalar, a `String`, an enum without payloads and the address of what
  is observed or lent are one word each, and the participant holds the word itself and
  no place in memory. One that is lent, or has a part that is, has a place for the whole
  body. Where several ways meet, each of them brings the words that a later action takes,
  and no others.
- [REQ-CG-0119] A participant that is lent a word gets the place where the word lies. A
  verb takes the word when it begins, and what it has made of it goes back to the place
  on every way on which the verb returns. The participant of the caller holds then
  what the verb left there. A part that lies at no address where a value of its type can
  lie, such as a field of a packed struct or the bits of a pack, is lent and observed at
  a place beside it for as long as the callee acts.
- [REQ-CG-0121] A value of several parts lies at one place of the frame, which is there
  from the beginning of the verb, so a turn of a loop takes no new one. A value of 64 KiB
  or more has a block of its own instead while its participant has storage. The parts of a
  new value are ready before its place gets any of them, so a value can be made of parts
  of the one that it replaces.
- [REQ-CG-0122] A callee writes a result of several parts where the caller says. This is
  the place of the participant that takes the result, when nothing lies there yet and
  nothing in the call takes part from there, and a place beside it otherwise. The value
  that a verb returns is made in that place from the beginning.
- [REQ-CG-0123] No byte of a new value stays as it was at its place before: the bytes that
  no part covers are zero. Each element of a new array is zero.
- [REQ-CG-0124] An arena of `N` bytes is a place of the frame: `N` bytes that are aligned
  for 16, and behind them the number of bytes that are given away. `place` takes the next
  bytes that are aligned for the type of the value, writes the value there, and stops the
  program where the rest of the arena is too small. A participant that gets every value
  from a placement has no storage of its own: it is the value in the arena. An arena that
  is given to a place which holds one empties that arena, whose storage stays
  (REQ-CLEAN-0068 in ADR-0030).
- [REQ-CG-0125] The end of a value of several parts is the call of a function, one for
  each type in a unit, that takes the address of the value. It runs the drop contract of
  the type and then ends the parts, the one that is declared last first. An enum ends the
  payload of the variant that it holds, an array its elements from the last one to the first
  one, and a box its contents before its block is freed. A value that is one word, and a
  type whose end is a single step, end where the action stands.

**A box is built by a terminator.** Whether there is a block for the value is known only
when the program runs, and the two answers leave different things behind: with a block the
parts are in the box, and without one they still lie where they were and have to end
(REQ-STD-0022 in ADR-0147). So `box` is no call. The terminator `box` names the value as a
tree of its parts, because no place holds the whole value before the block does
(REQ-STD-0019), and it has two ways out. On the way without a block the parts that were to
be handed over are still there, and each one whose end acts ends there.

## Programs that change

No step changes a program by intent. Each step is a refactoring with a parity
gate. Where a step finds a program that the old pipeline accepted and built
wrong, or rejected for a reason that was an artifact, the difference is a fix
of its own. The owner sees the program before it lands, and the program is
listed here.

### Step M1

"Before" is release 0.8.0.

**Accepted now, refused before.**

- A package interface that names a type of the language by any of its names.
  `open verb half(erg value: f64, erg ratio: f32, erg bits: u7) -> f64 { return value; }`
  was refused: "the type `f64` resolves to no declaration". The interface now
  reads
  `verb wire::half(erg value: builtin::f64, erg ratio: builtin::f32, erg bits: builtin::u7) -> builtin::f64`.
  The name a program writes is the type the compiler makes (REQ-CG-0049).

**Builds now, failed to build before.**

- A role performed for `u7` or `f64` and used through a generic verb of
  another module. One module has
  `open role Sized { verb size(abs self: Self) -> Int; }` and
  `open verb measure[T: Sized](abs value: T) -> Int { return size(self: abs value); }`.
  The other has
  `perform Sized for u7 { verb size(abs self: u7) -> Int { return 7; } }` and
  calls `measure(value: v)` with `erg v = 5u7;`. The check passed before and
  after. The build stopped with an internal error ("performed method has no
  static symbol") and now gives a program that prints `7`.
- A binding without a written type that holds the value of an operator over a
  number of a type parameter, and that a generic verb then takes. With
  `verb id[X](dat x: X) -> X { return x; }`,
  `verb neg[T: Numeric](erg a: T) -> T { erg c = -a; return id(x: c); }`
  ended the compiler at the check: "type `T` reached semantic analysis
  unresolved" (BUG-0285, GitHub issue #222, REQ-TYPE-0047 in ADR-0068). The
  binding had the name `T` without the identity of the type parameter. It now
  builds, and `neg(a: 7)` gives `-7`. The same holds for `(-a)`, `-(-a)`,
  `-id(x: a)`, `-copy(value: a)`, the negation of a field, of an `if` and of a
  `case`, and an `if` or a `case` whose every arm is a negation, whether the
  binding is given to a generic verb, bound again or chosen by a conditional.

**Rejected now, accepted before.**

- A drop contract for a type of the language.
  `perform Drop for Map { verb drop(ins self: Map) { } }` is `E1169`, and so
  is the contract for `SerializationError`, `Region[u8]`, `VolatileAddress[R]`
  and `VolatileWriteAddress`, with its target or without. The language says
  how a value of its own type ends (REQ-CLEAN-0094). A contract would be a
  second last action of the same owner. The rule held for `Buffer` and
  `Option` already; it now holds for every name of the list.
- A `return` without a value in a verb that returns a value.
  `verb pick() -> u32 { return; }` is `E1028` at the `return;`, whatever the
  type of the result (REQ-OWN-0108 in ADR-0152, BUG-0283, GitHub issue #219).
  In such a verb a `return` is the act that hands the value to the caller, and
  it names the value. Before, it was rejected only for `Int`, `Bool`,
  `String`, `Buffer` and `Array`. For every other result the check passed. The
  build then stopped with an internal error when a path reached the bare
  `return;`, and the program built and ran when no path did. So three kinds of
  running programs are rejected now. The bare `return;` is written and no path
  reaches it: `verb pick() -> u32 { return 7u32; return; }` gave `7`. The verb
  is never called. The result is a type parameter that a call gives `Void`:
  `verb pick[T]() -> T { return; }` called as `pick[Void]()`.
- A `return` in a verb that declares no result, or `Void`.
  `verb pick() { return; }`, `verb pick() -> Void { return; }` and
  `verb pick() { return 3; }` are `E1172` at the keyword `return`
  (REQ-OWN-0107 in ADR-0152, BUG-0284, BUG-0286, GitHub issue #220). The verb
  hands nothing to its caller, so the act of handing over has no place in it;
  it ends at the end of its body, and `if`/`else` chooses what runs. Release
  0.8.0 accepted every form in a verb that declares no result: the bare
  `return;`, a `return` with a number, an owner such as `Buffer[4]` or an
  `erg` parameter, a call, a `case` or an `if` with a value, in a method of a
  `perform`, a generic verb, a test and the entry point, and where no path
  reaches the `return`. `verb main() { return 3; }` built and ended the
  process with the status 3; `verb main() -> Int { return 3; }` declares what
  it hands over. In a verb that declares `Void` release 0.8.0 accepted the
  bare `return;`.
  `verb pick(erg f: Bool) { return case f { true => { }, false => { greet(); }, }; }`
  passed the check and stopped at run time with "a path that leaves goes on"
  when an arm ended.
- A region whose element has no fixed size, written in a generic declaration
  or in a type argument (decided with the owner on 2026-12-22).
  `verb g[T](abs r: Region[Map], abs t: T) -> Int { return 0; }`,
  `g[Region[Map]](n: 0)` for `verb g[T](abs n: Int) -> Int`,
  `struct G[T] { r: Region[Map], t: T, }` and
  `enum H[T] { K(Region[Map]), L(T), }` are
  ``E1088: type `Map` has no fixed size, which `Region` and `size_of` need``,
  and so are `Void`, `SerializationError`, `VolatileAddress[V]`,
  `VolatileWriteAddress[V]` and another region as the element. A region is a
  window onto elements of one size (REQ-TYPE-0048 in ADR-0074), and no action
  can hand over a participant of `Region[Map]`. The same type in a plain
  parameter was `E1088` in release 0.8.0 already; in these four places the
  check passed.

**Accepted now, by the records of the nodes.** The type of a node is its record,
whatever form the program gave it.

- An unsuffixed `1.5` in a field, a payload and an element of the type `f32`
  (REQ-CG-0058, REQ-TYPE-0087). `R { x: 1.5, }` was `E1033` and
  `Option[f32].Some(1.5)` was `E1043`. So was a constant `const K: f32 = 1.5;` in
  such a field (REQ-CG-0062).
- An action of the language takes a number by its type (REQ-TYPE-0086 in
  ADR-0119). `println(value: x)` with `erg x: u16 = 5;` was `E1021`, and so was
  the range of `crc32` with an `Int` in it (GitHub issue #365). So were
  `crc32_matches(buffer: abs b, start: 0, end: n, expected: sum)` with an `Int` and
  `expected: -1`, and the numbers of `validate_fixed_frame` (GitHub issue #381).
  `println(value: true)` passed the check and did not build (GitHub issue #366).
- The count of a compound shift has a type of its own in every place
  (REQ-CG-0084, GitHub issue #364). `s.n <<= c;` with an `i64` field and a `u8`
  count was `E1033`.
- An element is written while another field of its owner is handed over
  (REQ-CG-0083, GitHub issue #367). `s.xs[0] = 7;` after `eat(b: dat s.note)` was
  `E1005`.
- A position that no value reaches judges no type (REQ-TYPE-0077).
  `if if c { return 1; } else { return 2; } { }` was `E1063`, and
  `k += if c { return 4; } else { return 5; };` was `E1025` for an `Int`.
- An operand that no value reaches (REQ-TYPE-0077, GitHub issue #379), for every
  operator, on either side and on both.
  `erg r = n + (if c { return 1; } else { return 2; });`, `n < (...)`,
  `ready && (...)`, `side == (...)` and `(...) << 2u8` were `E1025`.
- A number beside a `?` takes the type of the place (REQ-TYPE-0079).
  `z = z + if c { p(x: 1)? } else { 3 };` with a `u8` was `E1025`.
- The value of an `if` that ends an arm is the value of that arm
  (REQ-TYPE-0061). `erg n = case c { 0 => { if a { 7; } else { 2; } }, _ => {
  return 0; }, }; println(int: n + 1);` was `E1025` for the operands of `+`.
- A verb that is written with `-> Void` is an action beside any arm of a `case`
  whose value nobody takes (REQ-TYPE-0060). It was `E1025` beside a number.
- The owned result of a role method is an owner like the result of a verb
  (REQ-OWN-0038, GitHub issue #370): `take(b: dat mk(self: abs w))` was `E1010`.
- A view that a slot holds stands in an arm beside a name, a field, a payload and
  the `abs` result of a verb, where the place only observes (REQ-CG-0081).
  `Option[abs Page].Some(if c { pages[0] } else { p })` was `E1025`. No program
  makes an `Array[abs Page, 2]` yet (`E1166`).
- A generic verb with a bound takes a view of a type that performs the role
  (GitHub issue #372). `show[abs Page](v: abs p)` passed the check and did not
  build.
- A struct literal that holds an arena beside a conditional value.
  `H { a: Arena[64](), n: if c { 1 } else { 2 }, }` ended the compiler.

**Rejected now, by the records of the nodes.** Most of these programs passed the
check and did not build, or changed a participant that they only observed.

- The arms of a `case` that a place receives hand over one type, and each hands a
  value over (REQ-TYPE-0054, REQ-TYPE-0055, REQ-TYPE-0059, REQ-TYPE-0060,
  REQ-TYPE-0062):

  | Program | Now | Release 0.8.0 |
  |---|---|---|
  | `erg n: Int = case c { 0 => { if a { "text"; } else { 2; } }, _ => 3, };` | `E1025` | not built |
  | `erg n: Int = case c { true => "t", false => "u", };` | `E1027` | not built |
  | `erg n: Int = case c { 0 => { "t"; }, _ => 3, };` | `E1025` | not built |
  | `erg x: Int = case c { 0 => { case c { 1 => note(), _ => 4, }; }, _ => 3, };` | `E1141` | not built |
  | `return case c { true => { case c { true => { note(); }, false => { note(); }, }; }, false => { return 2u32; }, };` | `E1025` | not built |

- A literal in a block arm that the place cannot hold (REQ-TYPE-0056).
  `erg x: u8 = case c { 0 => { 300; }, _ => 3, };` is `E1068`; it stopped the
  program at run time.
- A place compares the slots of a type with how they are held (REQ-TYPE-0081,
  GitHub issue #323). `o = Option[abs Page].Some(p);` for an `o` of the type
  `Option[Page]` is `E1027`. It was accepted, and the page had two owners.
- A view that `?` hands over is assigned to no owner (REQ-VIEW-0112 in ADR-0046,
  GitHub issue #374). `o = rb(b: abs a)?;` for an owner `o` and a verb `rb` that
  gives `Result[abs Page, E]` is `E1019`, as `erg o = rb(b: abs a)?;` was. It was
  accepted, and the program released the page of `a` twice.
- A type parameter is no declared type of its name (REQ-TYPE-0081).
  `p.size` in `verb width[Page](abs p: Page)` is `E1031`, also when the program
  declares a `struct Page` with that field.
- A change through a part that only observes (REQ-VIEW-0122 in ADR-0046).
  `append(handle: ins h.p, byte: 7u8)` for an `abs` field `p` is `E1095`.
- A length of another type than `Int` (REQ-TYPE-0086 in ADR-0119). `Buffer[n]`
  with `erg n = 5u8;` is `E1021`, as it was with `erg n: u8 = 5;`.
- A constant is a value of its declared type (REQ-CG-0062). `return K;` with
  `const K: u8 = 200;` in a verb `-> Int` is `E1026`.
- A call that gives `abs Page` to a type parameter whose values the verb hands on,
  binds, assigns, drops, returns, lends with `ins` or stores in a field that is
  written with `erg` (REQ-OWN-0129 in ADR-0046, GitHub issues #371 and #377) is
  `E1025` at the call. It passed the check and did not build.

- A temporary of a type with a drop contract, where the contract is one of an
  instance (REQ-CLEAN-0102 in ADR-0027, GitHub issue #375). With
  `perform Drop for Row[Int] { ... }` the holder `See { r: mk(), }` with a field
  `abs r: Row[Int]` is `E1160`, and `abs v = ref if c { mk() } else { o };` is
  `E1061`, as both were for a type without type arguments. The first was accepted
  and the contract never ran. In a generic verb a `Row[T]` is judged so too: the
  contract of its temporary ran twice.

- A written count of a shift below zero (REQ-TYPE-0088 in ADR-0044, GitHub issue
  #384). `n << -1`, `n >>= (-1);` and `const X: Int = 1 << -1;` are `E1093`. They
  passed the check, and the program stopped where the shift was reached. For a `u8`
  the count was `E1068`.

- An assignment to a slot that a type argument makes observing (REQ-VIEW-0124 in
  ADR-0046, GitHub issue #382). `t.v = u.v;` with `erg t: Cell[abs Page]` is
  `E1095`, as it is for a field that is written with `abs`. It passed the check in
  a verb that nothing could call, because no such holder could be made.

- A place that one argument observes and another one hands over (REQ-OWN-0131 in
  ADR-0020, GitHub issue #387). `see(b: abs page.text, n: eat(b: dat page.text))`
  is `E1016`, as it was for a whole binding, and so is `see(p: abs page, n: eat(b:
  dat page.text))`. Both were accepted, and `see` read released memory. The actions
  of the language that observe a buffer and `raw_slice` are judged so, and for a
  whole binding they give `E1016` in place of `E1021` and `E1005`. `a == turn(side:
  dat a)` for an enum is `E1016`, and `line(page: abs p).text[eat(page: dat p)]` is
  `E1005`; both were accepted.

- A performed method whose parameter or result holds something else than its role
  declares (REQ-TYPE-0090 in ADR-0014, GitHub issue #388). `-> Option[abs Page]` for a
  role that writes `-> Option[Page]` is `E1059`, at every depth of the type arguments,
  and so is the reverse. It was accepted: through a `dynamic` value the page was
  released twice, or never for a `dat` parameter, and through a role bound the
  compiler stopped.

- `meta copy` on a generic declaration that has a drop contract for one of its
  instances (REQ-COPY-0033 in ADR-0124, GitHub issue #389). `meta copy struct Row[T] {
  count: Int, }` with `perform Drop for Row[Int]` is `E1146`, as it was without type
  arguments. It was accepted, and the contract ran once for the owner and once more for
  its copy.

- A literal without a suffix that no `Int` holds, as the byte of `append` or a number of
  `crc32`, `crc32_matches` and `validate_fixed_frame` (REQ-TYPE-0091 in ADR-0119, GitHub
  issue #390). `append(handle: ins b, byte: 4294967297)` is `E1068`. It was accepted and
  appended the byte 1. `expected: 3421780262` is `E1068` too; it was compared as a
  negative number and matched nothing. `expected: 3421780262u32` runs as before.
  So it is for `copy(value: 4294967297)`, which was 1, and for the `start` and the
  `length` of `raw_slice` (GitHub issue #394).

- A second drop contract for one type (REQ-CLEAN-0104 in ADR-0027, GitHub issue #391).
  A second `perform Drop for Page` is `E1156`. In one file it passed the check and did
  not build; beside the contract of a module, the one of the program was left out
  without a word.

- A drop contract whose target or methods no performance may have (REQ-CLEAN-0105 in
  ADR-0027, GitHub issue #395). With `struct Row[T]`, `perform Drop for Row[T]` and a
  contract for an unknown type are `E1023`, one for `Row` or `Page[Int]` is `E1053`, and
  a second method `drop` is `E1057`. The contract for `Row[T]` was accepted and never
  ran; most of the others passed the check and did not build.

- A role named `Drop`, in a program or in a module (REQ-CLEAN-0106 in ADR-0027, GitHub
  issue #396). It is `E1055`: the language declares it. It was accepted, also unused. A
  type that performed the role of the module had no cleanup of its own, and beside a
  drop contract it did not build.

- A constructor written for a struct that has the name of an enum (REQ-TYPE-0093 in
  ADR-0136, GitHub issue #397). With a `struct Option[T]` of the program,
  `Option[Int].Some(4)` is `E1152` and `Option[Int].None` is `E1031`, as for any
  other struct. The compiler stopped with an internal error; so it did for a struct of
  one module and an enum of another with one name, and for the constructor of a type
  that a module does not declare, such as `a::Option.Some(4)`. In a `verb f[Mode](..)`
  beside an `enum Mode`, `Mode.On` is `E1031` and `Mode.Set(4)` is `E1152`. They
  passed the check; for `f(x: 4)` the build stopped with the same error, and for an
  `f` of the enum itself the program ran.

- A part of a place that only observes it, for a field that owns (REQ-OWN-0132 in
  ADR-0046). `Own[abs Page] { v: c.v, }` and `{ v: pages[0], }` with `struct Own[T] {
  erg v: T, }` are `E1033`, as `{ v: page, }` was. They were accepted. So are, for an owned
  field, the field of a `Cell[abs Buffer]` and an arm of a conditional that gives such a
  part; both were accepted, and the owner was released twice.

- An `erg` argument that names a slot which only observes its participant
  (REQ-OWN-0135 in ADR-0046, GitHub issue #393). `te(p: erg c.v)` for `erg c: Cell[abs
  Page]` is `E1010`, as `te(p: dat c.v)` is. It was accepted, and the page was released
  twice. So was `c.v?` for a `Cell[abs Result[Page, Fault]]`, which is `E1010` too.

- An omitted `ins` at a role method that shares its name with a verb of the unit
  (REQ-OWN-0061 in ADR-0060). `add(self: abs a, k: k)` for a role method `add` is
  `E1016`, as it is without the verb. The verb's name let it pass, and the change of
  `k` was lost.

- A verb named `Ok`, `Err`, `Array` or `Arena` (REQ-TYPE-0092 in ADR-0134, GitHub
  issue #334). It is `E1022`. With `verb Ok(erg k: Int) -> Int` a call `Ok(3)` was the
  verb in one place and the constructor in another, and where the verb gave a
  `Result` the compiler stopped. A verb `Array` or `Arena` ran.

**Accepted now, by the one question about a drop contract.** A holder whose type
has no contract, beside a contract for another instance (REQ-CLEAN-0102). With
`perform Drop for Row[Int] { ... }` a `Row[Bool]` that observes `p` may be stored
in a binding that was declared before `p`. It was `E1018`: the end of the
`Row[Bool]` was taken for an action on its view.

**Accepted now, by what a type holds.** A value of a type that only names a
resource among its arguments (REQ-CLEAN-0103 in ADR-0125, GitHub issue #376).
With `struct Row[T] { n: Int, }` and an owner `o` of the type `Row[Buffer]`,
`abs v = ref if c { mk() } else { o };` and `c && eat(r: dat o)` were `E1061`, as
if a value had to be released. The first did not build from a generic verb. A
type that names a larger type of its own declaration in such an argument ended
the compiler for want of memory.

**Accepted now, by the roles of an action.** `append` is lent every place that a
verb with `ins` is lent (REQ-OWN-0130 in ADR-0046, GitHub issue #378):
`append(handle: ins line.text, byte: b)` after `eat(b: dat line.note)`, an element
`ins parts[1]` and `ins (line.text)`. Each was `E1016`.

**Accepted now, by the views that an owner can hold.** What a temporary observed
is mutable again when an owner that cannot hold such a view was taken out of it
(REQ-VIEW-0123 in ADR-0046, GitHub issue #380). `erg c = two(b: abs a).c;` left `a`
frozen to the end of the block, so `a[0] = 1u8;` was `E1011`, `drop(a);` was
`E1009`. `return both(b: abs local, p: abs p).seen;`, where the type of `seen` views
a page alone and `p` is an `abs` parameter, was `E1018` for the buffer `local`. In a
generic verb a part that is, or owns, a value of a type parameter keeps every view of
the temporary, as before: the type that is given for it may hold one.

**Accepted now, by the role of a slot.** A slot that observes takes an owner and a
view of its type, however the slot is declared (REQ-VIEW-0124 in ADR-0046, GitHub
issue #382). With `struct Cell[T] { v: T, }` the literal `Cell[abs Page] { v: page, }`
was `E1033`, and so was `Seen { v: pages[0], }` for a field `abs v: Page` and an
`Array[abs Page, 2]`. In a generic verb `Cell[T] { v: value, }` with `abs Page` for
`T` passed the check and did not build.

**Accepted now, by what an operator does.** `==` and `!=` observe both operands, so a slot
that a type argument makes observing is compared like a field that is written with
`abs` (REQ-VIEW-0125 in ADR-0046). `c.v == Side.Left` for `erg c: Cell[abs Side]` and
`sides[0] == Side.Left` for an `Array[abs Side, 2]` were `E1025`.

**Accepted now, by the callee that a call takes.** `x = tell(self: abs a);`,
`v[0] = tell(self: abs a);` and an arm `{ tell(self: abs a) }` take the number that the
role method `tell` gives, beside a verb `tell` that gives nothing (REQ-OWN-0134 in
ADR-0152). They were `E1141`. The reverse, a method without a result as the value of an
arm beside a verb that gives a number, is `E1141` in place of `E1025`.

**Accepted now, by the type that a role is performed for.** `Hold[Page]` and
`Hold[abs Page]` are two types and have performances of their own (REQ-TYPE-0089 in
ADR-0014, GitHub issue #383). `perform See for Hold[abs Page]` beside
`perform See for Hold[Page]` was `E1156`, and `see(self: abs seen)` for a `seen` of
the type `Hold[abs Page]` was `E1069` with a performance for it alone. A
`perform See for Hold[abs Page]` whose method is written with `abs self: Hold[Page]`
is `E1059`. It was accepted, and answered a call for a `Hold[Page]`.

**Accepted now, by the place that receives an `Ok` or an `Err`** (REQ-TYPE-0094 and
REQ-TYPE-0095 in ADR-0136, GitHub issues #332 and #334).

- One that is given to a place whose type a declaration does not say by itself:
  `erg q = load(self: abs a); q = Ok(9);` beside a verb `load`, and
  `V[Page] { r: Ok(p), }` with `struct V[T] { r: Result[abs T, Int], }`. It was judged
  at the type of another place, or at none.
- One before a `?` or an arm that leaves, in an argument of a role method, of a
  generic verb or of a verb that shares its name (REQ-TYPE-0079). It was `E1067`.
- `erg b = wrap(item: k + 1); b = Ok(6);` with a generic verb `wrap`. It passed the
  check and did not build.
- The call `Ok(self: abs a)` of a role method with this name.
- `take(self: abs a, k: abs 5)` with a role method that takes a `u8` beside a verb
  `take` that takes an `Int` (REQ-OWN-0136 in ADR-0066). The number was made for the
  verb.

**Accepted now, by the callee that a call names** (REQ-CG-0095).

- A method of a role with the name `print`, called as a value or as a statement.
  `erg x = print(self: abs c, value: 5);` was `E1141` and `print(self: abs c, value: 5);`
  was `E1021`: the call was taken for the action of the language. A call that names its
  receiver is chosen by the role (REQ-TYPE-0014 in ADR-0134), for every such name alike.
- An argument of a generic verb that is a call of a method: `same(x: tag(self: abs c))`
  with `verb same[T](erg x: T) -> T`. It was `E1052`, and `E1025` beside a verb `tag` that
  takes another type, because `T` was asked from that verb or from none. The same holds
  for a field of what the method gives, `same(x: pair(self: abs c).a)`.
- `raw_slice(length: 2, start: 1, buffer: abs input)` as the result of a verb. It was
  `E1066` (no origin for the view) unless the buffer was written first.
- A `meta realtime` method `seek` of one role that calls the `seek` of another role on a
  `dynamic` participant. It was `E1129`, a call of itself by its name. A method that
  reaches itself through the other role stays `E1129`.

**Built now, by the declaration that a type names** (REQ-CG-0035, REQ-CG-0096). A
program that declares a `struct T` and hands a value of it to another verb inside a
verb with a type parameter `T`: `verb outer[T](dat t: T) -> T { erg k = hold(x: dat
made(n: 5)); .. }` with `verb made(erg n: Int) -> T` of the struct. It passed the check
and did not build: the instance `outer[Int]` took the struct for its parameter.

**Built now, by the body that a call names** (REQ-CG-0089, REQ-CG-0095). A program whose entry verb
is called by another verb, by a method or by an instance of a generic verb: `verb again(abs n: Int)
-> Int { if n > 0 { return main(); } return 3; }`. It passed the check and did not build ("callee
`actus_root__verb_main` is unavailable"): the entry verb has a symbol of its own, and only its own
body knew that symbol. A call of `main` in `main` built before.

**Rejected now, by the callee that a call names** (REQ-CG-0095, REQ-VIEW-0091 in ADR-0146). A
change of the buffer that a view of `raw_slice` observes, when the label `buffer` does not
stand first: `abs v = ref raw_slice(length: 2, start: 1, buffer: abs b); eat(b: dat b);
println(int: v[0] as Int);`. The view had no origin, the buffer was not frozen, and the
program read memory that `eat` had released. Handing the buffer over, assigning it or an
element of it is `E1011`, lending it with `ins` is `E1016` and dropping it is `E1009`, as with
`buffer` first. The change is accepted after the block that the view ends with. The order of
the labels decided nothing for any other action of the language.

**Accepted now, by the body that a call enters** (REQ-EFF-0004 in ADR-0095, REQ-CG-0095). `A` and
`B` perform `Run`, `run` of `B` calls `helper`, and `helper` calls `run(self: abs a)` with an `A`.
`meta realtime verb top() -> Int { return helper(x: 3); }` was `E1129`: the call had an edge to the
method of every type that performs the role. So was a type that performs two roles with a method of
one name, when one of the two leads to the other. With `meta bounded` such a program was `E1130` for
a recursive path; it now is judged by the limits that its verbs declare.

**Rejected before and after, by the body that a call enters** (REQ-EFF-0004). A program with a
recursive path and a fault of a participant reports the fault first: `loops(x: x, n: n - 1)` for
`erg x: T` under `meta realtime` was `E1129` and is `E1016`. A verb with `meta stack_limit` that no
target proves is `E1863`; it now is `E1861` when `helper[Int](x: 3)`, with its type argument
written, leads to a C function without a claim, as `helper(x: 3)` was, and it no longer is `E1858`
for the method of another type.

**Rejected now, by the drop contracts that a release runs** (REQ-EFF-0013 in ADR-0091). The facts of a
unit say which owners end in a body and which bodies a program has, so a contract of a verb now holds
for the releases of the verb too.

- `verb quiet() -> Int { erg c = Cell { n: 7, }; return 1; }`, when the drop contract of `Cell` has the
  effect `filesystem`, is `E1121` until `quiet` declares it. It is `E1125` in a `meta realtime` verb and
  `E1124` in a `meta deterministic` one. So are `drop(c);`, `c = Cell { n: 9, };`, `make().n`, an
  owner that holds a `Cell` in a field, a payload, an element or a box, and a `Cell` of another module.
- `meta bounded(max_calls: 0u32)` over a verb in which a `Cell` ends is `E1130`; one call is what it
  needs. A `Cell` whose drop contract has no `meta bounded` is `E1130` with any limit.
- `consume(value: dat c)` with `verb consume[T](dat value: T)` is `E1121` at the call, until
  `consume` declares the effect.

**The fix of an argument, by the callee that the call names** (REQ-CG-0095). `take(self: abs c,
other: d)` takes the method `take` of a role, whose `other` is `abs`. The fix of `E1016` was
offered as safe and wrote the role that a verb `take` declares, `dat`; it writes `abs`, and
there is a fix also without such a verb and for a function of C. The same holds for the
label that `E1012` proposes.

**Accepted now, by one judgement of a test program** (REQ-MOD-0032 in ADR-0149).
A test that calls a verb of a `serialize` contract, `frame_encode(...)`, was `E1069`
in `actus test` and accepted by `actus check`. It now builds and runs.

**Stops the run now, where one test failed before** (REQ-MOD-0032). A fault that
only the value of a constant shows, `bytes[LAST]` with `const LAST: Int = 9;` and an
`Array[u8, 4]`, was found when the executable of the directory was built. The
other directories ran, `actus test --list` listed the test, and a filter that named
another test of the directory ran that test. It is now reported before the first
test, by `--list` and with a filter too, as the same fault with the literal `9`
always was.

**Rejected now, by the type of what a view observes** (REQ-TYPE-0097 in ADR-0119, GitHub
issue #400). `abs x = ref 4294967297;`, `abs x: Int = ref 4294967297;` and
`look(x: ref 4294967297)` are `E1068`. The programs printed 1. A view takes part in an
action and changes nothing about what it observes, so the literal is the `Int` that it is
in `erg x = 4294967297;`. `ref 4294967297i64` stays accepted. `abs x = ref -(-2147483648);`
stopped at run time and is `E1138`.

**Rejected now, by the number that `~` takes** (REQ-TYPE-0100 in ADR-0119, GitHub issue #408).
`erg x = ~4294967297;` is `E1068`, and so is the same operand in an argument, a sum, a cast and
an arm. The number was cut to an `Int` first, and the program printed -2.

**Rejected now, by the number that `-%` takes** (REQ-TYPE-0102 in ADR-0119, GitHub issue #415).
`erg x = -%4294967297;` is `E1068`, as it is under `~`, in the same places. The number was cut to an
`Int` first, and the program printed -1. `-%(-(-2147483648))` is `E1138`, as it is under `~`: the
operand has no result, and the program always stopped. `-%2147483648` is accepted as before.

**Rejected now, by the declaration of a struct** (REQ-TYPE-0099 in ADR-0046, GitHub issue
#404). A second `struct A { n: Int, }` in one file is `E1029`, like a second declaration
with other fields. It passed the check. A struct that two imports reach, and equal structs
of two modules, are accepted as before.

**Rejected now, by the types of a further verb** (REQ-TYPE-0098 in ADR-0014, GitHub issue
#401). `verb more(erg k: Nowhere) { }` beside the verb of a role is `E1023` and
`verb more(erg k: Option) { }` is `E1053`. Both passed the check and did not build. So is
every other type that a free verb cannot name: `Void` (`E1141`), `Arena` without its size
(`E1076`), `Array[Int, 0]` (`E1083`) and `Region[Map]` (`E1088`). A program with one of
these four built when nothing used the parameter.

**Rejected now, by the performer** (REQ-TYPE-0101 in ADR-0014, GitHub issue #409). A verb
that a `perform` block for `Page` holds beside those of its role writes its `self` as `Page`.
`verb more(abs self: Other)` there is `E1059`; it passed the check and could not be called.

**Rejected now, by the block it stands in** (REQ-PARSE-0008 in ADR-0014, GitHub issue #411). A
verb of a `perform` block has no type parameters: `verb more[T](abs self: Page, dat k: T)` there
is `E0003` at the `[`, as it is in a role. It passed the check, no call of it was accepted, and
the program did not build. Write it as a free verb.

**Rejected now, a view of a value that nobody holds** (REQ-OWN-0105 and REQ-OWN-0138 in ADR-0129,
GitHub issue #412). `abs v = ref first(r: abs mk(), m: if k > 5 { return 9; } else { k });` is
`E1016` at `mk()`, as it is with `m: k`. So is a part of such a value, `abs mk().p`, an argument
of a call that gives a value with a view in it, and the buffer of `raw_slice`. Bind the value with
`erg` first. An `abs` argument of a call that gives no view is accepted as before.

**Rejected now, by the owners of the language** (REQ-OWN-0137 in ADR-0074, GitHub issue
#403). The assignment of a region hands it over. After `a = b;` the use of `b` is `E1005`,
`a = v;` from a view is `E1010`, `a = a;` is `E1096`, and a view of `a` or `b` that is read
afterwards makes the assignment `E1011`. Both bindings owned one region before, and it
ended with the first of them.

**Rejected now.** An `Ok` or an `Err` that no place receives (REQ-TYPE-0063,
REQ-TYPE-0094). `if k > 5 { Err(k)?; }` took the result of the verb for the type of
the value that `?` opens. It is `E1067`, and the message offers `return Err(k);`.
`(if c { Ok(5) } else { Err(6) })?` is `E1067` too. With the type written both run as
before.

**Accepted now, whatever a later argument does** (REQ-OWN-0138 in ADR-0129, GitHub issue
#399). `take(r: P { n: 1, }, m: if k > 5 { return 9; } else { k })` was `E1016` at `r`, and
so was every fresh value for an `erg` or `dat` parameter without a role word before an
argument that can leave.

**Accepted now, a part of a new value that a call observes** (REQ-OWN-0138, GitHub issue
#407). `look(r: abs mk().p, m: if k > 5 { return 9; } else { k })` was `E1010` for a value field
or an element, at any depth. For an `erg` field it was accepted, and **runs otherwise**: the
field was taken out, so the rest of the value ended before the call and the contract of a value
that has one never ran. The whole value now ends after the call, with its contract.

**Accepted now, a part of a new value that a field or a payload observes** (REQ-OWN-0138, GitHub
issue #413). `F { n: k, p: mk().p, m: ask(n: k)?, }` was `E1010` for an `abs` field `p`, and it is
accepted, as it is with `m: k`, when the end of `mk()` does nothing. So is an element, an `abs`
payload and a literal in a literal.

**Rejected now, a view that outlives a part of a new value** (REQ-VIEW-0127 in ADR-0046). When the
type of `mk()` has something to release or a drop contract, `abs v = ref mk().p;` is `E1010`, and
`F { p: mk().p, m: k, }`, an `abs` payload and an element that is written with `abs` are `E1160`.
The whole value ends with the statement and the view does not. An arm of an `if` or a `case` is
judged alike, and a holder that a `case` over such a value gives is `E1018`. The programs passed the
check: the part was copied or taken out, and the contract of the whole value never ran. Bind the
value with `erg` first. A call that observes `mk().p` is accepted as before.

**Rejected now, an owner with a drop contract that ends without a part** (REQ-CLEAN-0107 in
ADR-0027, new code `E1175`). With `perform Drop for Page`, `verb part(dat page: Page) -> Buffer {
return page.text; }` ended `page` without its contract. So did every other end: a scope, `?`, `break`,
`continue`, `drop`, an assignment, a value that nothing holds (`make().text`), and a field with a
contract inside an owner without one. Give the part a new value before the end, or hand over the
whole. In a generic verb a `Row[T]` is judged for a `T` that has the contract (REQ-CLEAN-0102).

**Rejected now, a payload taken out of an enum with a drop contract** (REQ-CLEAN-0107). `case dat act
{ Act.Send(bytes) => .., }` ended `act` without its contract. Observe the payload with `case act`.
**Runs otherwise, a part of a new value that `ref` names** (REQ-OWN-0105 in ADR-0129).
`look(t: abs ref page().tag)`, `ref page().tag;`, `(ref page().bytes)[0]` and `(ref page()).n` took the
part out of the value: the drop contract of the page did not run, and an element,
`look(b: abs ref page().rows[1])`, was released twice. The whole page ends once, after the action, as
without `ref`. `look(t: abs (ref page()).tag)` was `E1016` and is accepted like `page().tag`.

**Runs otherwise:** an arm of `case dat` that takes nothing (`Act.Send(_)`, `Act.Count(n)` with a
scalar, `Act.Idle`) runs the contract at its end, as an arm `_` did. It was left out.

**Accepted now, an element of the value that a conditional chooses** (REQ-OWN-0139 in ADR-0133).
`look(o: abs (if c { arr() } else { arr() })[1])`, the same with `case`, and a field of the element
were `E1010`, and were accepted with an index that can leave. Arms of which one names an owner and
another makes a value stay rejected.

**Accepted now, a new buffer** (REQ-OWN-0140 in ADR-0129). `buffer_length(buffer: abs Buffer[3])`, a
buffer that a call gives and a part of a new value were `E1021`, for `crc32` too.

**Rejected now, the number that a shift moves** (REQ-TYPE-0103 in ADR-0119). `4294967297 << 2u32` is
`E1068` where the place expects no other type than `Int`. It was 4. `--2147483648 >> 1u32`
is `E1138`, as without the shift; the program stopped with an integer overflow.

**Accepted now, an index that can leave** (REQ-OWN-0138, GitHub issue #414).
`ma().a[if k > 5 { return 9; } else { k }].n` was `E1010` for a value field or an element `a`, and
it is accepted, as it is with `[k]`. For an `erg` field it was accepted, and it **runs otherwise**
when the type of `ma()` has a `Drop` contract: the contract runs once and never ran before.

**Runs otherwise, the byte of a new buffer** (REQ-CLEAN-0040 in ADR-0125). `Buffer[3][i]` never
released the buffer, whatever read the byte. It ends after the read, as `mk()[i]` does; what the
program prints is the same.

**Rejected now, a view of an element of a value that nobody holds** (REQ-VIEW-0127 in ADR-0046,
GitHub issue #414). `abs v = ref rows()[if k > 5 { return 9; } else { k }];` is `E1010` for an
element that owns a resource, as it is with `[k]`. Bind the array with `erg` first.

**Rejected now, a new owner in a field that observes** (REQ-VIEW-0098 in ADR-0046, GitHub issue
#413). `Held { b: make(), n: ask(n: k)?, }` for an `abs` field `b` is `E1160`, as it is with
`n: k`: nobody owns the buffer. The literal was accepted because of the `?`. Bind the value with
`erg` first.

**Accepted now, a view of an element of an observed array** (REQ-VIEW-0126 in ADR-0046, GitHub
issue #410). `abs v = ref k[0];` for an `abs` parameter or binding `k`, and `ref k[0]` for a field
written with `abs`, were `E1004`, also for a nested array and for a field that is an array.

**Accepted now, a new buffer as an argument** (REQ-OWN-0038 in ADR-0129, GitHub issue #406).
`take(r: Buffer[2], m: k)` was `E1016` for an `erg` parameter and `E1010` for a `dat` one, with
and without the role word. The verb takes the buffer over, as it takes the result of a call.

**Judged by the action, not by the first letter of its name** (REQ-TYPE-0096 in
ADR-0136). A verb `Pick` was taken for a constructor by the steps before the
analysis. `Pick(a: tell(k: 1), b: if c { return 4; } else { 2 })` now evaluates its
arguments as `pick(...)` does and prints the same number, and an argument that
`pick` rejects is rejected for `Pick`.

**Prints another number.** An `ins` number that a verb passes on without the word
comes back changed (REQ-OWN-0133 in ADR-0060, GitHub issue #385). With
`verb go(ins k: Int) { bump(k: k); }` the program printed the number as it was before
`bump`; it now prints what `bump` made of it, as `bump(k: ins k)` always did.

**Runs otherwise.** A replaced value ends with its contract, also where the
contract is one of an instance (REQ-CLEAN-0102, GitHub issue #375). `o = y;`,
`h.r = y;` and `a[0] = y;` for a place of the type `Row[Int]` run the contract of
the value that stood there, as they do for a type without type arguments. It was
never released.

A `String` that is lent with `ins` and gets a new value holds it after the call
(REQ-CG-0086 in ADR-0147, GitHub issue #398). `verb set(ins text: String) { text = "b"; }`
passed the check, and the program stopped with a memory fault.

A region that a field, an element, an enum or the result of a verb holds is the region
itself (REQ-CG-0087 in ADR-0147, GitHub issue #403). `region_read(region: abs h.r, ...)`
failed or read other bytes, and a new region that a verb gave to an `ins` parameter was
lost.

An element of an `Array[abs Page, 2]` is the view that it holds (REQ-CG-0088 in ADR-0146,
GitHub issue #402). `pages[1]` of such an array that a C function gives read another
place, or stopped with a memory fault, when a page is not as large as one address, and an
`Array[abs Buffer, 2]` read no header.

**Builds now, by the place that an arm observes** (REQ-CG-0088). An arm that names an
element of an `Array[abs Page, 2]` beside an arm that names a page or a view of one,
`ref if c { page } else { pages[0] }`, passed the check and did not build. So was such an
element beside a field, a payload, an element of an owner or the view that a verb gives.

**Rejected before and after, with another diagnostic.**

- A dropped `Ok(1);`. It was `E1120`, as if a `Result` were lost, and is `E1067`: no
  place says which `Result` it would be (REQ-TYPE-0094).
- An `Ok` or an `Err` whose payload has another type is `E1043`, like every
  constructor (REQ-TYPE-0087). `actus test` and the editor said `E1025`.
- `Ok()` and `Ok(1, 2)` for a place of the type `Result[Int, Int]` were `E1015` and
  are `E1041`, as REQ-TYPE-0057 in ADR-0154 says for every constructor. `Ok(self: 3)`
  was `E1042` and is `E1069`: with the label `self` it calls a role method
  (REQ-TYPE-0095), and no role has one of this name.
- A diagnostic that prints the identity of a type prints `builtin::<name>`
  for every name of the list. `meta repr(C) struct P { x: u7, }` gave
  ``E1134 ... unsupported C ABI type `unknown::u7` `` and now gives
  `` `builtin::u7` ``. The same holds for `Map`, `Void`, `Region[u8]` and
  `SerializationError`.
- `verb pick(erg flag: Bool) -> u32 { if flag { return; } }` was `E1028` at
  the body and is `E1028` at the `return;`.
- A `return` in a verb that declares `Void` was `E1026`
  (``return type mismatch: expected `Void`, found `Int` ``) at the `Void` of
  the signature and is `E1172` at the keyword `return` (REQ-OWN-0107). The
  `return` is reported before what follows it is read:
  `verb pick(abs p: Pair) -> Void { return p; }` and
  `verb take(dat v: Void) -> Void { return v; }` were `E1026` and are `E1172`,
  and `verb pick() { return missing; }` was `E1003` and is `E1172`.
- `verb pick(erg c: Bool) -> u32 { if (if c { return; } else { return; }) { } }`
  was ``E1063 `if` condition must be `Bool`, found `unknown` `` and is
  `E1028` at the first `return;`.
- `verb pick() -> Int { return; }` was `E1028` with the message "verb must
  return a value on every path" and is `E1028` with the message
  "`return` without a value; write the value this verb hands to its caller".
- An operator in an argument of a generic call, over a participant whose type
  is written with type arguments. With
  `verb id[X](dat x: X) -> X { return x; }`,
  `erg s = Array[Int, 2](); erg t = Array[Int, 2](); erg r = id(x: dat s + t);`
  was ``E1023 unknown type `Array[Int,2]` `` at the call and is
  ``E1025 type mismatch for `operands` in `addition operator`: expected `integer`, found `Array[Int,2]` ``
  at the operand. The same holds for `Option[Int]` and for a declared type
  such as `H[Int]`. With a unary operator, `id(x: -s)` was `E1023` and is
  ``E1010 invalid dat argument `operator expression` ``. An operator is an
  action on numbers and `s` is a participant of another type, so the fault is
  at the operator. The type exists; the old message said it did not. A
  declared type without type arguments was reported this way already.
- A written type that is not well formed, where a fixed size is needed
  (REQ-TYPE-0052 in ADR-0074). The written type is checked as a type, whole,
  before the size of any element in it is asked. `size_of[Map[Int, Int]]()`
  and `Region[Map[Int, Int]]` are
  ``E1053 wrong number of type arguments for `Map`: expected 0, found 2``, as
  in release 0.8.0, and `VolatileAddress[R]` where `R` is not `meta volatile`
  is `E1134`. Release 0.8.0 asked the size first for some names, and these
  were ``E1088 type `Option` has no fixed size, which `Region` and `size_of` need``:
  `Option`, `Option[Int, Int]`, `Boxed`, `Boxed[Int, Int]`, `Result[Int]`,
  `Buffer[8]`, `String[Int]`, `Int[Int]` and `Usize[Int]` (now `E1053`),
  `Arena` without a capacity, `Arena[0]`, `Arena[Int]` and `Arena[1, 2]` (now
  `E1076`), and `Box`, with or without type arguments (now
  ``E1023 unknown type `Box` ``). A fault inside the type is reported the same
  way: `Option[Map[Int, Int]]` is `E1053`, `Option[Nope]` is
  ``E1023 unknown type `Nope` `` (`E1052` inside a generic declaration), and
  `Option[VolatileAddress[R]]` is `E1134`. Each is the diagnostic the same
  type gets in a binding or a parameter. A region that stands before the
  faulty part does not hide it: `Result[Region[Buffer], Map[Int, Int]]` was
  `E1088` and is `E1053`, in `size_of`, a parameter, a field and a written
  type argument. `Buffer`, `String`, `Option[Int]`, `Result[Int, E]`,
  `Arena[64]`, `Boxed[R]` and an enum are well formed, and each gets the
  answer it got before.
- `E1088` names the element that has no fixed size. With `struct Row[T] { v: T, }`,
  `size_of[Region[Region[u32]]]()` and `size_of[Row[Region[Map]]]()` named
  the whole written type (``type `Region[Region[u32]]` has no fixed size``).
  They now name the element of the region, `Region[u32]` and `Map`, and point
  at it. Release 0.8.0 named the element already where it was `Buffer`,
  `String` or `Option[Int]`.
- A region of `Map`, `Void`, `SerializationError`, a volatile address or
  another region, in a program that has a second fault later in the same
  verb. The size is asked where the type is written, so `E1088` is the fault
  reported. `verb f(abs r: Region[u32]) -> Int { erg q: Region[Map] = r; return 0; }`
  was ``E1027 type mismatch for `q`: expected `Region[Map]`, found `Region[u32]` ``
  and is ``E1088 type `Map` has no fixed size, which `Region` and `size_of` need``
  at `Map`. The same holds for a result (`-> Region[Map] { return r; }` was
  `E1026`), a struct literal (`Row[Region[Map]] { v: r, }` was `E1033`), a
  written type argument (`id[Region[Map]](x: abs n)` was `E1025`) and a
  constructor (`erg o = Option[Region[Map]].None;` was `E1120`).
  `verb f() -> Option[Region[Map]] { return Option.None; }` was `E1053` for
  the `Option.None` and is `E1088` for the result, which is written first.
- `erg m = id(x: dat Map[Int, Int]());` was
  ``E1052 type parameter `X` of `id` cannot be inferred`` and is
  ``E1053 wrong number of type arguments for `Map`: expected 0, found 2``.

### Step M2

**Accepted now, refused before, by the type of the place** (REQ-TYPE-0056).
`erg n: u32 = if k == 1 { 4294967295 } else { 1 };` was `E1068`, and so was the same
literal at the end of a block arm of a `case`, for every type that holds more than an
`Int`.

**Rejected now, accepted before** (REQ-TYPE-0056). A literal that the place cannot hold
at the end of an arm of an `if` that has left before it:
`erg x: u8 = if a { return 1; 300 } else { return 2; 3 };` is `E1068`, as it was in a
`case` and where one arm only leaves. No path reaches the literal.

### Step M3

**Rejected now, the type of a checksum** (REQ-TYPE-0105 in ADR-0119). `crc32` gives an
`i64` and no `Int`. So `erg sum: Int = crc32(buffer: abs b, start: 0, end: 4);` is
`E1027`, and the sum of a checksum and an `Int` is `E1140`. The program writes the
conversion, `crc32(buffer: abs b, start: 0, end: 4) as Int`, which stops it at a checksum
above 2147483647. Before, the program stopped at the next call that took such an `Int`, and
the console wrote a number that the type does not have.

**Stops later, with the same error** (REQ-CG-0039 in ADR-0133). The place of an argument
is an element that is not there, and a later argument prints:
`see(page: abs pages[9], n: shout())`. The participant is taken when the call acts, so
`shout` prints first and the program stops then. Before, this was so when the later
argument was an `if`, and the program stopped ahead of `shout` when it was a plain call.

**Different bytes, the same results.** What a `zero_on_drop` value leaves behind is
overwritten in every place (REQ-CLEAN-0108 in ADR-0102). An `i128` in an arena lies at an
address that is aligned for 16 bytes (REQ-CG-0124). The LLVM back end stopped such a program
with a segmentation fault, where the address was aligned for 8.

## What changes besides code

- **Unit tests of M1.** Tests that asked a deleted function, built the value of an
  arm from a text or matched a record without the type that it names were
  rewritten or removed with the function. No assertion about a program changed.
- **Public types.** `Binding` of the lowered program has no kind any more: its
  name says the type (REQ-CG-0049). Since M3e the public module has no cleanup plan:
  an end is an instruction like every other one.
- **The editor.** The type of a literal in `actus/semanticModel` is the one of its
  record (REQ-DIAG-0035 in ADR-0127). Definition, hover, references, rename, signature
  help and the call hierarchy take the callee of a call from its record, so the method of
  a role and a verb of the same name are two declarations; where the package does not
  check they list every callee that is possible (REQ-DIAG-0036, REQ-DIAG-0037 in ADR-0141).
  The tool `signature` of the MCP server lists the methods of roles too.
- **Tests.** The parity harness (M3, M4) is new test infrastructure (about
  1 500 lines). Tests that assert generated names or rewrite shapes
  (`tries::nested`, `tries::conditional`, `hoist` unit tests, `result_constructors`
  tests) are replaced by MIRA snapshot tests. Native and diagnostic tests do
  not change.
- **Docs.** AGENTS.md section 1 and 2 (pipeline and source structure);
  `docs/guide` compiler chapters; chapter 01 section 5 of the Manuscript
  (pipeline diagram); ADR-0066 (the remaining generated locals become MIRA temporaries),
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

- **Option 2 (MIRA for code generation only).** Not adopted as the end state:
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
