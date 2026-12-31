# ADR-0066: Compiler-generated Scalar Locals for Role-qualified Calls

- Status: Accepted and implemented; the generated local of a scalar argument was
  removed on 2026-12-27 (REQ-OWN-0136), and REQ-OWN-0066 stays for the locals of
  ADR-0125
- Date: 2026-10-05
- Decision owners: Actus language and compiler maintainers

## Context

Actus currently requires a named binding when a role-qualified call argument
needs an intermediate scalar value. This keeps ownership explicit, but it can
make small deterministic expressions unnecessarily repetitive:

```act
erg next: u32 = index + 1u32;
read(value: abs next);
```

The compiler can make this case shorter without hiding ownership transfers if
it materializes only a narrowly defined, pure scalar temporary. This feature
must not become a general temporary-variable generator or hide resource
lifetime, mutation, calls, or borrows.

## Decision

The compiler may normalize an eligible role-qualified call argument before
semantic role validation by inserting a compiler-owned scalar local. The
source language gains no new keyword and the formatter never prints the
generated binding.

The initial accepted form is a direct argument of a call expression that
occupies a statement, declaration initializer, return value, assignment
value, or control-flow condition. The argument must be pure and scalar:

```act
read(value: abs (index + 1u32));
read(value: abs samples[position]);
const VERSION: u16 = 7u16;
read(value: abs VERSION);
```

The normalized form is semantically equivalent to:

```act
erg __actus_generated_0: u32 = index + 1u32;
read(value: abs __actus_generated_0);
```

The generated local is compiler metadata, not a user-visible declaration. Its
initializer retains the original argument span for diagnostics and native IR
metadata.

[REQ-OWN-0066] Generated locals are scoped to the containing call statement or
expression and cannot be returned, stored in an aggregate, borrowed beyond the
call, or referenced by source code.

Nested calls and branch-valued expressions remain
explicit until a later normalization profile defines their evaluation order.

[REQ-OWN-0136] A scalar argument of a call is evaluated where it stands, without a
generated local, whatever the call names. (Added 2026-12-27; see "2026-12-27: a
scalar argument makes no participant" below.)

## Eligibility

An expression is eligible only when all of these conditions hold:

- the parameter role is `abs`;
- the inferred result is a known scalar primitive type;
- the expression contains literals, identifiers, grouping, unary operators,
  checked scalar arithmetic, bitwise operators, comparisons, and eligible
  scalar indexing;
- every identifier and index source is read-only for this evaluation;
- every subexpression is evaluated exactly once in source order; and
- no expression can allocate, mutate, move, borrow, call, perform I/O, or
  depend on an aggregate or resource lifetime.

A validated scalar constant identifier is eligible even though an ordinary
identifier remains explicit. Constant inlining runs after this normalization;
the compiler therefore materializes `abs VERSION` first so native semantic
reanalysis sees a scalar owner rather than an `abs` literal. This preserves the
source role without creating runtime constant storage.

`ins`, `dat`, and `erg` arguments remain place-based and require their current
explicit ownership rules. Buffers, arrays, structs, packs, enums, strings as
owned resources, calls, method calls, `try`, conditionals, case expressions,
assignment, mutation, and borrow expressions are rejected. The explicit
named-binding form remains the escape hatch for every rejected case.

Superseded for scalars by ADR-0126: a scalar expression is accepted as an `erg`
or `dat` argument (REQ-COPY-0022).

## Evaluation and ownership contract

- Generated locals are materialized in deterministic left-to-right order.
- Generated names are checked against source bindings and remain deterministic.
- Each initializer is evaluated exactly once.
- [REQ-OWN-0067, retired by ADR-0066] (REQ-OWN-0136 replaces it) The generated local receives `erg` ownership for the duration of the call
  expression and is exposed to the callee only through `abs`.
- [REQ-CLEAN-0072, retired by ADR-0066] (REQ-OWN-0136 replaces it) The local is cleaned up at the end of its call scope using the same scalar
  cleanup rules as an explicit owner.
- [REQ-OWN-0068, retired by ADR-0066] (REQ-OWN-0136 replaces it) A generated local never changes the ownership state of an input binding.
- Native lowering emits scalar computation and the existing call ABI; it must
  not allocate a buffer or introduce a runtime helper symbol.
- Object and executable emission must produce equivalent normalized behavior.
- Native constant inlining must preserve valid `abs` calls for scalar constants.

## Diagnostics and tooling

The compiler keeps the original argument span when it rejects an expression or
when a generated initializer fails type, borrow, bounds, or ownership checks.
Diagnostics explain that generated locals are limited to pure scalar
expressions and point users to an explicit binding for unsupported forms.

Formatter, hover, completion, semantic-model, and definition views operate on
the source AST. They must not invent or display generated declarations. Native
IR metadata may identify generated locals for compiler diagnostics and tests.

## Non-goals

- This ADR does not add implicit numeric conversions.
- This ADR does not generate temporaries for resources or aggregates.
- This ADR does not infer `ins`, `dat`, or `erg` ownership from arbitrary
  expressions.
- This ADR does not allow calls, allocation, I/O, or mutation inside an
  eligible generated initializer.
- This ADR does not replace explicit bindings where a stable name or lifetime
  is useful.

## Implementation gates

- [x] Define the eligible expression boundary and rejected categories.
- [x] Define single evaluation and deterministic ordering.
- [x] Define generated-local ownership and scope.
- [x] Preserve explicit bindings as the escape hatch.
- [x] Add semantic normalization and generated-local metadata.
- [x] Add accepted and rejected semantic tests.
- [x] Add native object/executable parity evidence.
- [x] Add native no-allocation evidence that distinguishes emitted runtime declarations from executed calls.
- [x] Preserve constant-qualified scalar `abs` arguments across native constant inlining.
- [x] Update the implementation guide after behavior is shipped.

## 2026-12-08: source code cannot name a generated local (bug #211)

A generated local is not a participant of the program: it holds the value of
one `abs` argument for one call and has no name the reader wrote. Its name was
chosen to differ only from the bindings the source declared, so a source that
wrote `__actus_generated_0` after such a call, without declaring it, read the
generated local: it could return it, store it in an aggregate or view it after
the call, against REQ-OWN-0066. The name of a generated local now differs from
every name the verb bodies of the program write, declared or only read,
assigned, dropped or passed. A name written in source therefore always means a
binding the source declared, or no binding (E1003). No identifier prefix is
reserved, and a program that declares a binding with such a name keeps it.

Two other forms were considered. A name no identifier can spell would change
the name the generated local carries in the semantic model, and a block around
the call cannot hold a declaration whose initializer is the call, whose binding
must stay visible after it.

## 2026-12-27: a scalar argument makes no participant

`read(value: abs (index + 1u32))` hands the verb a number. Since ADR-0126 a number
is a value and no participant: it has no role, no state and nothing to release, so
nobody has to own it for the length of the call. The generated `erg` local was made
when an `abs` parameter could only be given a binding. It was also wrong in kind.
The compiler made it before the analysis, when nothing knows what a call performs,
and took the type of the number from the verb that has the name of the call; for the
method of a role with that name it had to be left out.

The rewriting is removed. The argument is evaluated where it stands, for a verb, a
method and an action of the language alike, and it is judged at the type of the
parameter that the callee declares (REQ-CG-0095 in ADR-0148). No program changes: a
number that does not fit, a move inside the expression and an index out of bounds
are reported at the same places. The sections "Eligibility", "Evaluation and
ownership contract" and "Diagnostics and tooling" describe the removed form.

A local that the compiler does generate holds what a statement with a `?` has
evaluated before control can leave (ADR-0125). REQ-OWN-0066 is its rule: no source
can name it.
