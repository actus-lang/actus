# ADR-0152: A Return Hands a Value Over

- Status: Accepted
- Date: 2026-12-22
- Scope: the `return` statement in the grammar and in the syntax tree; verbs
  that declare no result or `Void`; the diagnostics `E1028`, `E1026` and
  `E1172`; the end of the body of a verb in code generation
- Related: ADR-0016, ADR-0052, ADR-0118, ADR-0125, ADR-0148

## Context

A verb is an action. Its signature names the participants of the action and,
after `->`, what the action hands to its caller when it ends. ADR-0118 made
`return` the only way a value leaves a verb.

Before this decision `return` had two meanings:

- with an expression it handed a value to the caller;
- without one (`return;`) it only left the verb.

The two meanings did not stay apart:

- `verb pick() -> u32 { return; }` passed the check for every result other
  than `Int`, `Bool`, `String`, `Buffer` and `Array`, and code generation then
  failed with an internal error (BUG-0283).
- `verb main() { return 3; }` was accepted, built, and ended the process with
  the status 3, although the signature names no participant that receives a
  value (BUG-0284).
- `verb pick(erg f: Bool) { return case f { true => { }, false => { greet(); }, }; }`
  passed the check. The built program stopped at run time with "a path that
  leaves goes on" when an arm ended, and the `if` form did not build
  (BUG-0286).
- The syntax tree held a `return` with an optional value, so every phase
  asked "is there a value?" again, and the code generator made `return`
  statements without a value of its own to end arms of a returned `case` in a
  verb without a result.

A bare `return;` adds nothing a body cannot say without it. A verb that hands
nothing over ends when its body ends, and `if`/`else` chooses what runs.

## The model

Take `verb area(abs shape: Shape) -> Int { return shape.width * shape.height; }`.

- The participants are `shape`, observed and unchanged, and the caller, who
  receives an `Int` when the action ends.
- `return` is the act of handing over. It names what is handed over, as a call
  names what it gives to a `dat` parameter. An act of handing over without
  the thing handed over is not an act.

Take `verb log(abs line: String) { println(string: line); }`.

- The signature names no receiver of a value. Nothing is handed over, so the
  act of handing over has no place in this action.
- The action ends when its last statement has run. Every participant is then
  in the state the body left it in: owners the verb still holds are released,
  loans go back to the caller.
- An author who wants only part of the body to run says so with `if` and
  `else`. `break` and `continue` leave a loop as before; they hand nothing to
  the caller.

`Void` after `->` and no result at all are one answer: the verb hands nothing
over. A scalar is a value (ADR-0126); a returned scalar is still a value that
is handed over, so nothing here depends on the type of the result.

## Decision

- [REQ-OWN-0106] A verb returns a value when its signature declares a result
  other than `Void`. A verb whose signature declares no result, or `Void`,
  returns nothing. Every phase reads this from the signature through one
  definition (`crate::ast::returns_value`): the parser, the analysis, the
  record of node types and code generation give the same answer for the same
  verb.
- [REQ-OWN-0134] (2026-12-27) Whether a call gives a value is the answer of the
  callee that the call takes, once the call is judged, and not of another verb of
  its name. `x = tell(self: abs a);` takes the number that the role method `tell`
  gives, also where the module declares a verb `tell` without a result. A call that
  is wrong in itself is reported as that, before it is said to give nothing.
- [REQ-OWN-0108] A `return` is the act that hands a value to the caller, and it
  names the value: the statement is `return <expression>;`. A `return` without
  a value is not a statement of the language. The syntax tree cannot hold one
  (the value of `Stmt::Return` is an expression, not an optional one), and no
  phase makes one: the arms of a returned `case` or `if` are lowered to
  `return` statements that name the value of the arm. In a verb that returns a
  value, `return;` is `E1028` at that statement, whatever the type of the
  result, in every verb with a body, at any depth, and whether or not a path
  reaches it. The message says what to write: the value this verb hands to its
  caller.
- [REQ-OWN-0107] A verb that returns nothing has no `return`. It ends at the
  end of its body, on every path. Every `return` written in it is `E1172`:
  `return;`, `return 3;`, a returned `case` or `if` whose arms hand a value
  over, hand none or leave, in a verb that declares no result exactly as in
  one that declares `Void`, in every verb with a body (a method of a
  `perform`, a generic verb, a test, the entry point), at any depth, and
  whether or not a path reaches it. The fault points at the keyword `return`
  and is reported before what follows the keyword is read, so one `return`
  gives one fault. The message says that the verb hands nothing to its caller,
  that it ends at the end of its body, and that `if` and `else` choose what
  runs.

- [REQ-OWN-0120] (2026-12-23, extended to every numeric result on 2026-12-24)
  A verb that declares a numeric result (`Int`, `Usize`, a sized integer, `f32`
  or `f64`) hands a value of that type over. A returned value of any other
  numeric type, a binding, a part, a call, a computed value, a constant or the
  value of an `if` or a `case`, is `E1026`, and so is a literal whose suffix
  names another type. The program writes the act that makes the declared type
  of the value: `return wide as Int;`. An unsuffixed literal names no type and
  settles to the result, as at any place. The same holds for the payload of a
  `Result`: the `?` of `return f()?;` takes the payload out of the `Result`
  that `f` hands over, and the `return` hands it to the caller as the payload
  that the signature names, so a payload of another numeric type is `E1026`,
  and the message names the two payload types.
- [REQ-OWN-0121] (2026-12-24) The payload that `?` takes out of a `Result` and
  a `return` hands to the caller (`return f()?;`) is a value of the type that
  the signature declares for the payload, whatever that type is: a struct, an
  enum, a `String`, a `Buffer`, an instance of a generic type or a type
  parameter. Two types are one when they name one declaration with the same
  arguments. A payload of another type is `E1026` at the expression. The type
  of the error is judged by the `?` itself (`E1025`).

### Why the caller receives the type that the signature names

The signature is the agreement between the verb and its caller: after `->` it
names what the caller receives when the action ends. Before 2026-12-23 a verb
that declared `-> Int` handed over a value of any integer type. A value that
is no `Int` was made one between the two participants, by an act that neither
the verb nor its caller wrote, and a value that does not fit an `Int` ended
the program there (`verb size(erg n: u64) -> Int { return n; }`). A participant
that takes a value (`dat`, a field, a payload) already judged the type that it
receives, and a caller is such a participant. A conversion is an act of its
own with a condition that can fail, so the verb writes it where it happens.

For the other numeric results the hole was in two forms. A literal was
accepted whatever its suffix named, so `return 5u16;` passed in a verb
`-> u8`, and `return 1.5f64;` in a verb `-> f32` passed the check and did not
build. The payload that `?` takes out was compared by the kind "no builtin
type", which every sized type shares, and then read as the type of the
signature: `return f()?;` with a `Result[u16, E]` in a verb
`-> Result[u8, E]` made the payload `300` the payload `44`. The caller was
handed a participant that nobody had made.

The same comparison took any two types without a builtin kind for one type.
With `struct Point { x: i64, y: i64, z: i64, }` and
`struct Store { erg bytes: Buffer, }` a verb `-> Result[Store, E]` could
`return` the `?` of a `Result[Point, E]`. The caller became the owner of a
`Store` that no action had made: its `bytes` was the number that `x` held, and
the cleanup at the end of the caller released that number as the address of a
heap block. Ownership says who releases a participant, so what is handed over
has to be the participant that the signature names, for every type.

### Where the rule is checked

The parser checks both rules. It reads the signature before the body
(REQ-OWN-0106), and it already reports, from the same fact, an expression that
ends a block of a verb that returns a value without a `return`. With the
syntax tree of REQ-OWN-0108 the parser must reject `return;` in any case,
because it cannot build the statement. Checking `return 3;` in a verb that
returns nothing in a later phase would give one rule two homes and two
orders of faults.

The analysis keeps the rule of REQ-OWN-0107 for a program that reaches it
another way than through the parser (a tree that a tool built or changed). It
reports the same `E1172` at the same place, before it analyses the value.

### Diagnostics

- `E1028` keeps its meaning, "the verb does not hand a value over on every
  path", and covers `return;` in a verb that returns a value, with a message
  of its own for that statement.
- `E1172` is new: a `return` in a verb that returns nothing. `E1026` (the
  returned value has the wrong type) does not fit it. `E1026` compares two
  types, and here no type is expected: the message
  ``expected `Void`, found `Int` `` suggested that a value of `Void` would be
  right, and it named `Void` twice or a form (`case`, `value`) for
  expressions that hand nothing over.
- `E1026` is again only the mismatch between the declared result and the
  type of the returned value.

### Code generation

The end of the body of a verb that returns nothing is not a `return`
statement of the program. The lowering ends the block that the last statement
went into with the cleanup of the scopes that end there, the write-back of
lent parameters, and a return instruction without a value. That instruction
belongs to the intermediate representation; no node of the program stands
behind it.

## Programs that change

Each program below was accepted by release 0.8.0 and is rejected now.

| Before | Now | Write instead |
|---|---|---|
| `verb done() -> Void { return; }` | `E1172` at `return` | `verb done() -> Void { }` |
| `verb note(erg n: Int) { println(int: n); return; }` | `E1172` | `verb note(erg n: Int) { println(int: n); }` |
| `verb show(erg n: Int) { if n < 0 { return; } println(int: n); }` | `E1172` | `verb show(erg n: Int) { if n >= 0 { println(int: n); } }` |
| `verb main() { return 3; }` | `E1172` | `verb main() -> Int { return 3; }` |
| `verb pick(erg f: Bool) { return case f { true => { a(); }, false => { b(); }, }; }` | `E1172` | `verb pick(erg f: Bool) { case f { true => { a(); }, false => { b(); }, }; }` |
| `verb pick() -> u32 { return; }` | `E1028` at `return;` | `verb pick() -> u32 { return 0u32; }` |
| `verb pick() -> u32 { return 7u32; return; }` | `E1028` at `return;` | `verb pick() -> u32 { return 7u32; }` |
| `verb size(erg n: u64) -> Int { return n; }` | `E1026` at `n` | `verb size(erg n: u64) -> Int { return n as Int; }` |
| `verb size() -> Int { return 7u8; }` | `E1026` at `7u8` | `verb size() -> Int { return 7; }` |
| `verb size() -> u8 { return 7u16; }` | `E1026` at `7u16` | `verb size() -> u8 { return 7; }` |
| `return f()?;` with `f() -> Result[u16, E]` in a verb `-> Result[u8, E]` | `E1026` at `f()?` | `erg wide = f()?; return Ok(wide as u8);` |
| `return f()?;` with `f() -> Result[Point, E]` in a verb `-> Result[Store, E]` | `E1026` at `f()?` | make the `Store`, or declare `-> Result[Point, E]` |

Rejected before and after, with another diagnostic:

- `verb pick() -> Int { return; }` was `E1028` with the message "verb must
  return a value on every path" and is `E1028` with the message that names
  the missing value.
- A `return` in a verb that declares `Void` was `E1026`
  (``expected `Void`, found `Int` ``) and is `E1172`.
- A program with a `return` in a verb that returns nothing and another fault
  after it reports the `return` first. `verb pick() { return missing; }` was
  `E1003` and is `E1172`.

## What does not change

- `return <expression>;` in a verb that returns a value, the check of its
  type (`E1026`) for a result that is neither numeric nor the payload of a `?`,
  the rules for what leaves with a returned value, and the exit lists of
  ADR-0125.
- REQ-OWN-0097: a path of a verb that returns a value that ends without a
  `return` is `E1028` at the body.
- `break` and `continue`.
- The join of the states of a participant after an `if` or a `case`
  (`E1061`). A verb that returns nothing and hands a participant over on one
  path only was written with an early `return;`. Written with `if`/`else` its
  arms leave the participant in different states, and the join rule rejects
  it as before. Such a verb hands the participant over in both arms or
  declares a result. Whether the join at the end of a body may differ is not
  decided here. ADR-0153 decides the join of such arms: the arm that still
  holds the participant releases it where it ends.
- A returned `case` or `if` with an arm that hands nothing over in a verb
  that returns a value (`E1025`, GitHub issue #223).
- "No result" and `Void` in the match of a role contract and in the `Drop`
  contract (`E1059`), `meta must_use`, the Returns section of documentation,
  and `Result[Void, E].Ok(g())` (`E1043`). ADR-0154 decides the last one: a
  payload slot of the type `Void` takes no argument, and `Ok(g())` is `E1141`.
- An instance of a generic verb whose result is a type parameter that a call
  gives `Void`: the check passes and the build stops with an internal error,
  as before.

## Consequences

- One meaning of `return`, in the grammar, in the tree and in every phase.
- A reader of a verb without a result knows that every path runs to the end
  of the body.
- Programs written with an early `return;` are rewritten with `if`/`else`.
- The code generator no longer makes statements that the language does not
  have.
