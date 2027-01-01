# ADR-0128: Ownership History

## Status

Accepted.

## Context

The semantic model records one ownership state and one access state per
binding: the state the binding has when the analysis of its scope ends. That
is enough to check a program, but it cannot answer what the state is at a
given place in the source.

Three uses need that answer:

- The binding-state tool of `actus mcp` (ADR-0127) tells an agent whether it
  may use a binding at a line. With only the state at the end of the scope, a
  value moved on line 5 is reported as moved on line 4 too, and an owner that
  a view froze on line 4 is reported as mutable, because the view has ended
  by the end of the scope.
- The memory graph of the language server (`actus/memoryGraph`) has a
  `transitions` list that stays empty, because nothing records a transition.
- Phase 57 replaces lexical liveness by liveness at the last use: a view ends
  at its last use instead of at the end of its block, and every E1011 and
  E1079 names the last use that keeps the view live. That needs, for each
  view and owner, the ordered places where its state changes and where it is
  used.

The analyzer already changes the state at these places; it only does not keep
a record of them.

## Decision

### The history is recorded, never read

[REQ-OWN-0073] The analyzer records an **ownership history**: for each binding,
the ordered list of the events that change its ownership or access state. An
event holds the binding, its kind, the source span of the construct that causes
it, and the ownership and access state after it. The kinds are:

- moved: by a `dat` argument, by binding or assigning the value to another
  owner, by a `case` on a `dat` subject, by a return, by a field initializer
  or a payload;
- dropped: by an explicit `drop` or by a replacement of the value it holds
  (after a replacement the owner holds the new value and stays active);
- reinitialized: a moved field path receives a value again;
- frozen and released: a view of the binding begins and ends;
- loaned and returned: an `ins` loan of the binding begins and ends;
- restored: at the start of a branch the analysis goes back to the state
  before the construct;
- joined: after an `if`, a `case` or a loop, the states of the paths are
  joined.

[REQ-OWN-0074] A loop body is analyzed once, from the state on entry, so the
paths that leave a loop join after it: a binding that they leave in another
state than it had gets a `joined` event there, as every event records a
change of state (REQ-OWN-0073), and no event is recorded at the start of an
iteration. The
cause of an event names the construct as data: the callee and parameter of a
`dat` argument or a loan, the borrow of a view and, when the view is stored in
an existing binding, that binding.

[REQ-OWN-0075] Recording is the only change. The analyzer never reads the
history to decide anything: the programs it accepts, the errors it reports,
their codes, messages and locations, and the code generated from the model stay
exactly as they are.

### The history agrees with the model

[REQ-OWN-0076] Replaying the history of a binding from its declaration must end
in the ownership and access state the model records for that binding at the end
of its scope. This is checked automatically:

- in every analysis of a debug build, so every test that analyzes a program
  checks it;
- by a unit test that fails when code in the semantic layer writes a
  binding's state without the recording setters;
- by a test that analyzes every program of the examples, the test fixtures
  and the standard library in the build the test suite uses.

A disagreement is a bug in the recording, never a reason to change the
analysis.

### The state at a place

[REQ-OWN-0077] The state of a binding at a place is the state after the last
event of that binding whose span starts at or before the place. Because a
`restored` event starts each branch, the last event before a place inside a
branch belongs to that branch's own path, not to an earlier branch. Before its
first event, a binding has the state of its declaration.

### Uses

- The binding-state tool of `actus mcp` reports the state at the requested
  place, with the event that caused it (for example "moved by the `dat`
  argument of `finish` on line 5").
- The language server may fill the `transitions` of its memory graph from the
  history.
- Phase 57 extends the history with use events and computes the end of a view
  from its last use. This ADR does not change liveness; it gives phase 57 the
  record it builds on.

## Consequences

- The model gains the history; its size grows with the number of state
  changes, not with the program text.
- Every place where the analyzer changes a state records an event. A new
  place that forgets to record one is caught by the agreement check.
- The semantic facts (ADR-0127) carry the history, and the binding lookup
  reports the state at a place instead of the state at the end of the scope.

## Alternatives Considered

### Re-run the analysis up to the place

Rejected. It would analyze a prefix of a verb that is not a valid program on
its own, and it would cost an analysis per question.

### Record a snapshot of every binding at every statement

Rejected. It is larger than the history, says nothing about why a state
changed, and gives phase 57 no events to work with.

### Let the analyzer use the history

Rejected for this decision. The history must first be shown to agree with the
current analysis everywhere. Changing the rules is phase 57's work, with its
own ADR.

## 2026-12-04: the memory graph carries the history

The "Uses" section says the language server may fill the `transitions` of its
memory graph from the history. This section makes it the rule. The extension
panel shows compiler facts only; before this change `transitions` held one
entry per binding, from `null` to its declared state, and a client that wanted
to show how a participant got into that state had to guess it from the source.

No language rule changes: no participant, role or state is added, and the
event records, the states and the analysis stay as they are. The language
server only sends what the compiler recorded.

- [REQ-OWN-0082] `transitions` of `actus/memoryGraph` lists, for every binding
  of the document, first the declaration entry it has always had
  (`source: "semantic-analysis"`), then one entry per event of the binding's
  history, in the order the analyzer recorded them (`source:
  "ownership-history"`). The whole list is ordered by binding index, then by
  recorded order. An event entry has `node` (the binding node id), `kind` (the
  event kind in lower camel case: `moved`, `dropped`, `reinitialized`,
  `frozen`, `released`, `loaned`, `returned`, `restored`, `joined`), `from` and
  `to` (each `{ "ownership", "access" }` in the state names of the semantic
  model; `from` is the state after the binding's previous event, and
  `Active` / `Mutable` before the first), `range` (the span of the cause, in
  the same UTF-16 conversion as the nodes) and `cause`. A document that has no
  analysis answers `transitions: []` as before.
- The `cause` is an object whose `kind` names the construct in lower camel
  case (`datArgument`, `ergArgument`, `explicitDrop`, `view`, `viewEnded`,
  `loan`, `loanEnded`, `branchStart`, `branchJoin`, and the rest of
  `OwnershipCause`) and whose other properties carry the names it involves:
  `callee` and `parameter` of an argument or a loan, `borrowId` of a view,
  `loanId` of a loan, `holder` (the node id of the binding a view is stored
  in, or `null`), `construct` (`if`, `case`, `loop`, `shortCircuit`) of a
  branch start or join, `field` and `struct`.
- [REQ-COPY-0027] A binding node of the memory graph (and a binding of
  `actus/semanticModel`) carries `scalar: true` when its declared type is a
  scalar type of REQ-COPY-0017 or `String` (REQ-COPY-0034), and `false` otherwise, so a client never
  infers it from the spelling of a type.
- The change is additive: `schemaVersion` stays 1, and the existing fields and
  entries keep their meaning. `actus/semanticModel` gains `scalar` and a
  `history` array on each binding, the events with the state after each one;
  the memory graph builds its entries from it.

One binding of a small program, in the order the list gives it:

```text
verb take(dat bytes: Buffer) { }
verb main(abs flag: Bool) -> Int {
    erg data = Buffer[2];
    if flag { take(bytes: dat data); return 0; }
    else { abs view = ref data; }
    return 1;
}
```

```json
{"node":"binding:2","from":null,"to":"Active","source":"semantic-analysis"}
{"node":"binding:2","kind":"moved","from":{"ownership":"Active","access":"Mutable"},"to":{"ownership":"Moved","access":"Mutable"},"cause":{"kind":"datArgument","callee":"take","parameter":"bytes"},"source":"ownership-history"}
{"node":"binding:2","kind":"restored","from":{"ownership":"Moved","access":"Mutable"},"to":{"ownership":"Active","access":"Mutable"},"cause":{"kind":"branchStart","construct":"if"},"source":"ownership-history"}
{"node":"binding:2","kind":"frozen","from":{"ownership":"Active","access":"Mutable"},"to":{"ownership":"Active","access":{"state":"Frozen","borrowIds":[0]}},"cause":{"kind":"view","borrowId":0,"holder":null},"source":"ownership-history"}
{"node":"binding:2","kind":"released","from":{"ownership":"Active","access":{"state":"Frozen","borrowIds":[0]}},"to":{"ownership":"Active","access":"Mutable"},"cause":{"kind":"viewEnded","borrowId":0},"source":"ownership-history"}
```

(each entry also has its `range`; they are left out here.)
