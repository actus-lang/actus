# ADR-0136: Constructors and the Dotted Spelling

## Status

Accepted.

## Context

ADR-0134 makes `verb(self: ROLE x, ...)` the only form of a call and rejects
the spelling `x.verb(...)` with E1152. The syntax tree still has one node,
`Expr::MethodCall`, for every `target.name(arguments)`, and that node carries
two different things:

- a method spelling, `counter.bump()`, which is no longer a call;
- an enum constructor, `Shape.Circle(2)`, `Option[Int].Some(1)` or
  `Result[Int, IoError].Ok(n)`, which builds a value.

The parser cannot tell them apart: whether `Shape` names a type is known only
once declarations and imports are resolved. The analyzer decides it in many
places, and code generation lowers constructors through the same node. The
audit of ADR-0134 step B0 found 17 places that read a constructor from a
`MethodCall`, among them the contextual `Ok(x)`/`Err(e)` normalization and the
generated serialization code, which build the node themselves. A variant
without a payload, `Mode.Idle`, is a field access, so a field access carries
constructors too.

A constructor is not an action. It has no signature with roles; it assembles
a value of an enum type from its payload. In the ergative model a verb acts
and its participants carry roles; a constructor names a value. Keeping it in a
node named after a method call, or after a field read, describes it as
something it is not, and it keeps a second call path alive in every analysis
that handles the node.

## Decision

### The spelling as written

[REQ-PARSE-0004] The parser records `target.name(arguments)` as a dotted call,
`Expr::DottedCall`: the spelling as written, before names are resolved. It
records `target.name` without arguments as a field access.

### Resolution before analysis

[REQ-TYPE-0015] Before analysis, a dotted call or a field access whose target
names an enum type (a declared enum, a generic enum such as `Outcome[Int]`,
`Option[T]` or `Result[T, E]`, with or without a module path) becomes a
constructor, `Expr::Constructor`, with the type, the variant and the
arguments; a variant without a payload has no arguments. The contextual
`Ok(x)` and `Err(e)` stay calls through analysis, which resolves them from the
expected type, and become `Expr::Constructor` before code generation
(REQ-CG-0015). A field access whose target is a
value stays a field access.

Every dotted call that is not a constructor is the method spelling, rejected
with E1152 and its fix (REQ-DIAG-0013, ADR-0134).

[REQ-TYPE-0016] The analyzer receives constructors, calls and field accesses,
never a dotted call.

### Code generation

[REQ-CG-0015] Code generation receives constructors, calls and field
accesses; a dotted call that reaches it is an internal error. Code that the
compiler generates (the serialization verbs, the normalized `Result`
constructors) builds `Expr::Constructor` directly.

## Implementation

1. Add `Expr::Constructor` and the resolution, and move every place that
   reads or builds a constructor through `Expr::MethodCall` or
   `Expr::FieldAccess` to it. No program changes meaning; every test passes
   unchanged.

   Step 1 resolves in the annotation pass of the declaration registry
   (ADR-0108), which every path that analyzes a program runs, and decides that
   a name is an enum as the analysis always did: by the simple name of an
   enum of the program, one that a namespace qualifies, or one of the
   compiler's own (`Option`, `Result`, `SerializationError`). The contextual
   `Ok(x)` and `Err(e)` become constructors in `normalize_program`, which
   already knows the expected type.

2. Remove the method-call path from the analyzer and code generation, and
   rename the remaining syntax node `Expr::DottedCall`: the parser, the
   formatter, the spans and the pass that reports E1152 are its only readers.
   That pass is the first step of the semantic phase, after the constructors
   are resolved and before the analysis and the case guards are checked; it
   takes the facts of the fix from the declarations only (the declared role
   of `self`, the verbs and methods of that name, the declared role of the
   receiver's binding), and a fix it cannot establish from them is `review`.
   `Expr::MethodCall` no longer exists.

## Consequences

- A constructor has one node, named for what it is; no analysis decides again
  whether a dotted call builds a value.
- The analyzer and both back ends have one call path, `Expr::Call`; the rules
  that applied to the method spelling stay covered by the explicit-form
  parity tests of ADR-0134 step B0.
- ADR-0134's sentence that the parser keeps the spelling only to report it is
  implemented by `Expr::DottedCall`.

## Alternatives Considered

### Decide in the parser by the case of the name

Rejected. A type name in PascalCase is a convention, not a rule the parser can
rely on, and a module path or a generic argument list does not settle it
either. A wrong guess would turn a method spelling into a constructor or the
reverse.

### Keep one node and rename it

Rejected. One node for a value and for a rejected call keeps every reader
deciding which one it holds, which is the second path this decision removes.
