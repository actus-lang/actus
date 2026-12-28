# ADR-0068: Canonical Generic Type Identity

- Status: Accepted for the Phase 35 compiler implementation
- Date: 2026-10-06

## Context

Generic nominal types can reach the compiler through different source spans,
public facade paths, and call sites. Those routes may render the same type name
while still producing separate internal values. Native emission exposed the
problem when a generic result crossed a nested facade: semantic checking
accepted the value, but native lowering could not reconcile the resulting
return representation.

The compiler also has two different naming needs:

1. semantic and cache layers need a stable structural identity for deciding
   whether two generic instantiations are the same type;
2. native definitions and ABI planning need a name that preserves information
   which affects representation, including ownership roles in a type
   application such as `Option[abs PathComponent]`.

Using either name for both purposes makes one layer lose information required
by the other. Source location and module traversal details must not create a
second semantic type, but they may still be retained as diagnostic or cache
context metadata.

## Decision

Actus uses one structured `TypeIdentity` value for the structural identity of
nominal type applications. It contains:

- the nominal declaration name;
- the ordered identities of all type arguments;
- const arguments represented by their type-level value names until Actus has
  a separate typed const identity representation.

`TypeIdentity` is immutable, comparable, hashable, and serializable to a
deterministic key for compiler-internal maps. Argument order is significant:
`Pair[Int, Bool]` and `Pair[Bool, Int]` are different identities.

The following data is excluded from structural identity:

- source spans;
- ownership roles on references (`erg`, `abs`, `dat`, and `ins`);
- parent or nested facade paths;
- call-site locations;
- display strings and diagnostic wording.

Ownership roles are excluded because they describe access and lifetime at a
use site. They are still validated by semantic analysis and remain relevant to
the ABI and layout contract. Native specialized definitions therefore retain
the ABI-aware canonical name derived from the original generic instance. For
example, the structural key `Option[PathComponent]` and the ABI-aware native
name `Option[abs PathComponent]` are intentionally different representations
of the same semantic generic declaration at different compiler boundaries.

## Pipeline contract

Every pipeline boundary follows this rule:

| Boundary | Identity contract |
| --- | --- |
| Semantic analysis | Record one `TypeIdentity` per nominal generic application. |
| Facade export propagation | Reuse the structural identity; facade traversal never forks it. |
| Generic cache | Index the applications of generic types by toolchain, identity and source span. The span is discovery context, not type identity. |
| Specialization | Take the instances of generic verbs from the records of the calls, by the declaration of the verb and the types it is given (REQ-CG-0096 in ADR-0148); preserve the ABI-aware canonical name on generated native definitions. |
| Layout registry | Key generic layouts by structural identity and compute representation from the substituted type and target configuration. |
| Native dependency planning | Compare reachable generic instances by the declaration of the verb and the types it is given. |
| Native emission | Use ABI-aware canonical names and full native signatures for definitions, declarations, and symbols. |

The native symbol binding table is scoped by module namespace and source
declaration. A unique-source compatibility fallback is allowed only when one
source declaration has one unambiguous symbol. Distinct declarations with the
same source name must remain distinct.

## Cache ownership and invalidation

Generic instance caches are compiler-owned and immutable after a compilation
plan is materialized. A cache entry is invalidated when any of these change:

- the compiler toolchain identity;
- the structural generic identity;
- the source span used to distinguish independent discovered instances;
- the target or ABI configuration used to compute native layout.

The cache may deduplicate equivalent structural instances inside one
toolchain, but it must not merge different ordered arguments, target
contracts, or ABI definitions. Cache keys are internal implementation data and
must not be persisted as application state or serialized into Actus runtime
formats.

## Compatibility and ownership

This decision does not change Actus source syntax, ownership rules, generic
argument validation, `Result` or `Option` layout, serialized formats, or public
facade visibility. It does not add implicit conversions between generic
instantiations. A real ABI mismatch remains an error and cannot be hidden by
structural identity matching.

## Evidence

- `TypeIdentity` structural equality tests exclude source spans and roles.
- Generic cache tests prove structural deduplication within one toolchain.
- Layout tests key substituted layouts by `TypeIdentity`.
- The test-only specialization trace proves that structural
  `Result[Item]` and ABI-aware `Result[abs Item]` remain distinct at the
  appropriate boundaries.
- Direct and nested facade native regression tests pass with 25 application
  tests and 0 failures.

## Consequences

The compiler can reuse one semantic generic identity across facade paths while
preserving the representation information required by native lowering. Source
locations remain available for diagnostics and cache discovery without
creating phantom types. Future const-generic or ABI identity extensions must
extend the structured identity contract and its tests rather than introduce a
second string-based identity scheme.

## Migration note

Compiler-internal generic cache keys now use `TypeIdentity` instead of a
display or source-location-derived string. Native specialized definitions keep
their ABI-aware canonical names, and external symbol bindings are scoped by
module namespace. This changes internal cache and symbol-planning behavior
only; Actus source syntax, public facade imports, ownership annotations,
serialized formats, and native ABI contracts remain source-compatible.

## 2026-12-09: the type arguments of a generic call name types (bug #241)

`pass[Option[Missing]]();` was accepted when `pass[T]` never used `T`: the
explicit type arguments of a call were checked against the bounds of the
verb's parameters, but a type written there was resolved only where the
signature used it. An unknown type took part in nothing and was never
reported, although the same spelling is `E1023` in an owner's type, a
parameter or a constructor.

No participant, role or state changes. A type argument is not a participant of
the call: it says which type the verb's action is instantiated at, so the type
it writes must exist, like a type written anywhere else.

- [REQ-TYPE-0030] Every type written as an explicit type argument of a generic
  call is resolved like any other type reference, whether or not the verb's
  signature uses the parameter it binds. An unknown type there, at any depth
  (`pass[Missing]()`, `pass[Option[Missing]]()`,
  `pass[Result[Int, Option[Missing]]]()`), is `E1023` at its own spelling. A
  const argument stays a value and is checked against its parameter as before.

Newly rejected: a generic call whose explicit type argument names a type that
does not exist, or that the calling module cannot see, at any depth, such as
`pass[Option[Missing]]();` and `pass[Option[m::Secret]]();` for a private enum
`Secret` of module `m` imported as a namespace (`E1023`, unknown type
`Secret`, as in every other type position). The unqualified
`pass[Option[Secret]]();` was already rejected with `E1109`. No program in the
tests, examples, documentation, standard library or downstream application changes.

### 2026-12-10: a call that a generic verb makes

- [REQ-CG-0035] A call that a generic verb makes with a type that names a type
  parameter or a constant parameter of that verb is specialized once for each
  type that the verb itself is given. Whether a type names a parameter is
  told by its identity, so the parameters of the two verbs may have any names
  and a type of the program may have the name of a parameter.

Before this note the parameter was looked for by name among the parameters of
the verb that is called: `zeroed[Option[U]]()` in `free[U]` was taken for an
instance of `zeroed[T]` with the type `U`, which the build then did not know.

### 2026-12-10: the instances of a generic verb come to an end

```actus
verb grow[T](dat value: T, abs n: Int) -> Int {
    if n > 0 {
        return grow(value: dat Box[T] { item: value, }, n: abs n - 1);
    }
    return 0;
}
```

A generic verb is one action for each type that its participants have
(REQ-CG-0035). `grow[Int]` calls `grow[Box[Int]]`, which calls
`grow[Box[Box[Int]]]`: a program has a fixed number of actions, and this one
would need one more for each of them. `actus check` accepted it and the build
did not end.

- [REQ-TYPE-0037] A call in a generic verb that gives the verb it calls a type
  that holds a type parameter of its own verb, and that is reached again for
  the type that it gives, is `E1171`. A type parameter that is given on
  unchanged, a type of no parameter and a chain of calls that does not come
  back are accepted, and so is a verb that the program never calls.

Newly rejected are programs whose build did not end.

## Correction of 2026-12-10: a payload type that holds a type parameter

A `case` read the payload of a generic enum with the argument of the value only
when the payload type was the parameter itself. `enum Held[T] { In(Row[T]), }`
could be declared and built, and every `case` on it was `E1023`.

- [REQ-TYPE-0039] The payload that a pattern names has the payload type that the
  enum declares, with the type arguments of the observed value in place of the
  enum's parameters wherever the payload type names one.

Newly accepted are the programs that match such an enum.

## Correction of 2026-12-11: a field of a generic struct

The type of a field was asked for in two ways, and one of them gave the type as
the declaration of the struct writes it. For `struct Holder[T] { erg value: T, }`
it gave `T` where the participant was a `Holder[Buffer]`, so
`buffer_length(buffer: abs holder.value)` was `E1021`, and a field read from a
call with written type arguments (`pack[U](value: dat u).n`) in a generic verb
was `E1031`, because the field was looked for before the call was analysed.

- [REQ-TYPE-0040] The type of the field of a value of a generic type is the type
  that the struct declares, with the type arguments of the value in place of the
  parameters of the struct. The value may be a call, with or without written
  type arguments.

Newly accepted are the programs that read such a field (bug #278).

## Correction of 2026-12-11: what the body of an instance means

A generic verb is one action, and each instance of it is that action for the
participants that the call gives it. The role that a participant performs, the
verb that a call reaches and the value that a part of the body makes belong to
the participant, so they are the instance's own. The compiler kept some of them
by the place in the source, which all instances share, and by the name of a
verb, and so used the answer of one instance for another:

- a call `wt(self: abs t)` of a generic verb `show[T: Tell]` reached the method
  of the first type that the program gave `show`, for every type;
- a call that a generic verb makes of another one without writing the types was
  found by the name of the verb that it calls, so a verb that calls
  `use(v: dat x)` and `use(v: dat y)` for two of its parameters did not build,
  and neither did a constant parameter that is handed on twice;
- two performances of one role for `Row[Int]` and `Row[Buffer]` were one place
  in the call graph, and a program with two drop contracts of that kind ended
  the compiler.

The rule is:

- [REQ-TYPE-0041] What the analysis finds in the body of one instance of a
  generic verb holds for that instance. A call `name(self: ROLE x)` is the
  method performed for the type that the instance has for `x`, and the
  performances of one role for two types of one generic declaration are two
  actions.

- [REQ-CG-0047] Each instance of a generic verb has a name of its own: no other
  instance has it, and no program can write it. `f[A_B, C]` and `f[A, B_C]`
  had one name, and so had `f[Int]` and a verb `f__Int` of the program, and the
  build stopped.

Newly accepted are the programs of the second and the third kind.

## 2026-12-11: a generic call that is an argument

The type of the value that takes part is known from the action that makes it.
`id(x: id(x: 4))` was rejected (`E1052`, or `E1023` at the declaration of the
verb), because the outer call asked what the inner one gives before it was
analysed.

- [REQ-TYPE-0047] A call of a generic verb gives what the verb declares, with the
  types that the call writes or that its arguments give. Another generic call
  takes its own types from that, however deep the calls stand in one another,
  also from the value that an operator computes of one (`id(x: id(x: a) + 1)`),
  and from a binding without a written type that holds such a value
  (`erg c = -a; id(x: c)`).

## 2026-12-22: a binding of an operator's value

An operator computes a value of its operand's type, and a binding without a
written type has the type of the value that it is given. With
`verb id[X](dat x: X) -> X { return x; }`,
`verb neg[T: Numeric](erg a: T) -> T { erg c = -a; return id(x: c); }` ended
the compiler: "type `T` reached semantic analysis unresolved" (BUG-0285, GitHub
issue #222). The type of `-a` was known by the name `T` alone, the binding took
that name without the identity of the type parameter, and the call of `id`
found a `T` that names no declaration. The type of an operator's value now has
the identity of its operand wherever it is asked: for a binding, for an arm of
an `if` or a `case`, and for an argument. REQ-TYPE-0047 names the binding, and
the programs are listed in ADR-0148.

## 2026-12-23: a type parameter has a name of its own

A signature declares who takes part in the action and as what. A type parameter
is a name in that signature which the caller fills in. The types of the language
are names that every signature already reads, and that no caller fills in. In
`verb f[Usize: Numeric](erg a: Usize, erg n: Usize) -> Usize` one name would
stand for both, so the signature would not say as what `a` takes part. The
compiler did not decide it either: in some places the name was the type
parameter and in others the type of the language. An owner written
`erg r: Usize` in such a verb was built as the `Usize` of the language, a
negative `i8` ended the program at the conversion, and with a parameter named
`Boxed` the verb was rejected with `E1053` (GitHub issue #224). A parameter that
stands for a constant had the same fault: in `verb f[Int: Usize]() -> Int` the
result was reported as the unknown type `2` (`E1023`).

- [REQ-TYPE-0066] A type parameter does not have the name of a type of the
  language, whether it stands for a type or for a constant (`N: Usize`). This
  holds for every declaration that takes type parameters: a verb, an external
  verb, a struct and an enum. The declaration is rejected with `E0031` at the
  name. (Changed 2026-12-27, GitHub issue #411: a verb of a `perform` was in this
  list. It has no type parameters now, REQ-PARSE-0008 in ADR-0014.)

A type of the language is a type that the compiler declares itself and that no
source file has: the integer types from `u8` to `i128`, `Int`, `Usize`, `f32`,
`f64`, `Bool`, `String`, `Void`, `Buffer`, `Array`, `Map`, `VolatileAddress`,
`VolatileWriteAddress`, `Arena`, `Region`, `Boxed`, `Option`, `Result` and
`SerializationError`. A type that the standard library or the program declares,
such as `BoxedError`, is not one. The compiler reads this from the one list that
it has, `language_declares_type`.

The rule is about type parameters only. A struct, an enum or a `pack` may still
have the name of a type of the language: it is one declaration with one
meaning, and its identity is its path.

`E0031` is a new code. `E0005` says that a declaration lists one name twice, and
`E1002` that a participant hides another one of the same body. Neither says that
a name already belongs to the language. The names that are keywords (`u8`, `f32`,
`Void`) were rejected before with `E0003`, "expected generic parameter name";
they have the same fault and now have the same code.

## 2026-12-25: what a participant offers before it is judged

A verb declares its participants. What a participant is, its declaration says
before the action begins; what happens to it, only the action says. A call
needs the first of the two before it judges anything: the type arguments that a
call leaves open and the method that a receiver selects depend on the types of
the participants, and the participants are judged with the roles and types that
the chosen signature declares.

- [REQ-TYPE-0084] What an argument offers to a type parameter, and a receiver to
  the search of its method, is the type that its declarations name before the
  action begins. The same holds for the part of a place that a field or an
  element is looked up in. The offer reads no owner, moves nothing and judges no
  index. The participant is judged afterwards, and its record agrees with the
  offer. A receiver that offers nothing, in a call of a name that no verb has, is
  judged first, and its method is searched by its record.

An offer comes from declarations: a name offers the type of its binding, a call
the declared result of what it names, a verb, a method or an action of the
language (REQ-CG-0095 in ADR-0148), a field and an element what the type before
them holds, a payload binding the slot of its variant, and a conditional what
its first arm that hands a value over offers. So `f(self: dat none())`, where
`none[T]` takes `T` from the parameter, and `eat(q: dat t.q)`, which hands over
one part and leaves the other, need no judgement of a participant before its
turn. An offer is a typing before the judgement, and it stays one: it says which
signature an action has and nothing else. It shares the rule of each form with
the records (REQ-CG-0082), and a build with debug assertions compares every
offer with the record of the node.

A participant without an offer gives no type: a generic call whose own type
arguments are open, and an action of the language. A type parameter that only
such participants fill is then open (`E1052`), unless the place gives its type.

A receiver has no offer either when such a call gives it, as the action of the
language in `next(self: buffer_length(buffer: abs b))` does. The call of a method offers what
the method that takes its receiver gives, so `next(self: next(self: 3))` needs no
judgement (changed on 2026-12-27 with REQ-CG-0095 in ADR-0148; before, no question
found the method). A receiver without an offer is the first participant of the
action, so it is judged where it stands, and only once. The action has begun by then: a place that another
argument lends with `ins`, in its written role or by the parameter of its name
in a role method of the action, is lent while the receiver is judged, and a
receiver that lends or writes the place is rejected (`E1065`). In a guard the
receiver is judged only when every role method of the name takes what a guard
may give (`E1062`). When the judged receiver performs no method of the name, the
call is `E1069`, as for a name that neither a verb nor a role has.
