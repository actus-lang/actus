# ADR-0126: Scalars Are Values

## Status

Accepted.

## Context

ADR-0059 rejected "implicit copy for every scalar" because a future
resource-like scalar type, such as a file handle or a hardware address held in
an integer, would then be duplicated silently and released twice. Its first gate
made `erg b = a` move an `Int`. ADR-0124 made every struct, enum and pack
move-only with a written `copy(...)`, called scalars "copy types without a
declaration", and left the question of where a scalar binding moves open as
bug #93.

The compiler never applied one rule to scalars. Today:

- `erg b = a` and `erg m = n` (from an `erg` parameter) move a scalar of every
  type (`Int`, `Bool`, `u8`, `f64`, `Usize`) and report the later use with
  `E1005`; a `dat` argument and a `case` on a `dat` subject move it too.
- An assignment (`b = a`), a struct field initializer (`P { x: a }`), an enum
  payload (`Option[Int].Some(a)`), an `erg` argument and a `return` copy a
  scalar and leave the source usable.
- `copy(value: abs a)` is accepted as a binding initializer but rejected as an
  `erg` argument with `E1016`, although the plain binding `a` is accepted
  there (bug #112). A scalar expression such as `a + 1` is rejected there too,
  and as a `dat` argument.
- An array moves on a binding and a field initializer whatever its element
  type, but reading a field of an element of the moved array (`xs[0].x`) is
  not checked, so a program that binds `erg ys = xs` and keeps reading `xs`
  compiles and two names use one array (bug #92). `copy(value: abs xs)`
  already accepts an array of copy types and rejects an array of resources
  with `E1021`.
- Inside a generic verb, `Option[T].Some(item)` does not move `item: T`, so a
  resource can be placed in two payloads and released twice (bug #100).
- The `&&`/`||` right-operand check (`E1061`) covers resource holders only; a
  scalar moved there was invisible (bug #129).

A reader cannot tell from a scalar's type whether reading it is a move, and the
standard library and the downstream application use `copy(value: abs x)` where the type system
has no reason to ask for it.

## Decision

### A scalar is a value

[REQ-COPY-0017] The scalar types are `Int`, `Bool`, `Usize`, the fixed-width
integers `u1..u128` and `i1..i128`, and the floats `f32` and `f64`. A scalar
has no ownership state.

[REQ-COPY-0018] Every read of a scalar binding is a copy of its machine word
and leaves the binding usable: a binding (`erg b = a`), an assignment, a struct
field initializer, an enum payload, an `erg`, `dat` or `abs` argument, a
`return`, a `case` subject and an element store.

[REQ-CLEAN-0053] The branch-join rule (`E1061`) has nothing to track for a
scalar, and a scalar is never released.

[REQ-COPY-0019] Parameter roles keep their meaning for the caller: `abs n: Int`
is a read-only value in the callee (it is passed by value, which is why an
`abs` field of scalar type is rejected with `E1147`), `ins n: Int` updates the
caller's binding in place, and `erg n: Int` or `dat n: Int` gives the callee a
value of its own.

For a scalar the caller's binding stays usable after every one of them.

[REQ-COPY-0020] `copy(value: abs a)` stays valid for a scalar and means the
same as `a`. It is never required; the guide presents it as the explicit form
for a reader who wants the duplication spelled out, not as a rule.

[REQ-COPY-0021] Its result is an owned value and is accepted wherever an owned
value is: an `erg` or `dat` argument, a return, a payload, a field initializer
(bug #112).

[REQ-COPY-0022] The same holds for every expression of scalar type: a literal,
an operator expression such as `a + 1` and a call that returns a scalar are
values and are accepted as `erg` and `dat` arguments.

This replaces the place-based rule of ADR-0066 for scalars.

[REQ-COPY-0023] One guard stays: a scalar field of a `meta zero_on_drop` owner
is not passed to a `dat` parameter (`E1145`), because the copy would leave
part of the secret where nothing zeroes it.

### A resource is never a bare scalar

The reason ADR-0059 gave against copying scalars is answered in the type, not
in the scalar: a resource is a struct, never a bare integer. A handle, a
descriptor, an address or any other value whose duplication would mean two
owners of one resource is held in a struct that is not `meta copy` and that
declares a `Drop` contract, as `Walker` in `std::fs` holds its `handle: Int`.
A public Actus API, in the standard library or in an application, does not
accept, return or store a resource as a bare scalar. The `unsafe extern "C"`
bridges that pass a handle to the runtime take it as `abs handle: Int` and are
private to their module; the owning struct is the only public form. This is a
standing rule for every API review.

### An array of copy types is a copy type, and the copy is written

[REQ-COPY-0024] An array is a copy type when its element type is a copy type: a
scalar, a `meta copy` struct, enum or pack, or another such array.

[REQ-OWN-0035] Like every aggregate (ADR-0124), an array moves on a binding, an
assignment, a field initializer, an enum payload, an `erg` or `dat` argument
and a `return`, whatever its element type.

[REQ-COPY-0025] It is duplicated only by `copy(value: abs xs)`, which the
compiler already accepts for an array of copy types and rejects for an array of
resources (`E1021`).

[REQ-OWN-0036] Reading a field of an element checks that the array is still
owned, so a use of `xs[0].x` after `erg ys = xs` is `E1005`, and the written
copy is the fix.

An array that holds a resource (`Array[Buffer, N]`) moves and cannot be
copied, as before.

### A type parameter is treated as a resource

Inside a generic verb the type `T` of a parameter or a binding is not known.

[REQ-OWN-0037] Every operation that moves an aggregate moves a value of type
`T`: a binding, an assignment, a field initializer, an enum payload
(`Option[T].Some(item)`), an `erg` or `dat` argument and a `return`.

The generic body is checked once, so it is checked for the worst case, a
resource. When `T` is a scalar at the specialization the move costs nothing
and releases nothing. `erg first = item` already moved `item: T`; the enum
payload now does too (bug #100).

### `&&` and `||`

With no ownership state on a scalar, the right operand of `&&` or `||` can
change the ownership only of an aggregate or a resource holder, which the
existing check covers (a struct moved there and used after the condition is
rejected). No new check is added; bug #129 is closed by this decision.

## Consequences

- `erg b = a` on a scalar, the reuse of an `erg` scalar parameter after
  binding it, a scalar given to a `dat` parameter and read again, and a scalar
  expression given to an `erg` or `dat` parameter compile. No program that
  compiled before stops compiling because of the scalar rule.
- `copy(value: abs scalar)` keeps compiling. The guide, the operator reference
  and the style guide describe it as optional for a scalar and required for a
  `meta copy` aggregate and for an array of copy types.
- A program that read an element of a moved array reports `E1005` at that
  read; the fix is `copy(value: abs xs)`. Compiler tests that relied on the old
  binding move of a scalar are changed only with the owner's approval, and the
  change is listed in the pull request.
- A generic verb that placed one `T` value into two payloads reports `E1005`.
- ADR-0059's rejected alternative "Implicit copy for every scalar" is
  superseded by this decision, with the resource rule above as the reason it is
  safe; its gate 32.1 statement that `erg b = a` moves an `Int` no longer
  holds. ADR-0124's context and its "Scalars" section point here.
- Bugs #92, #93, #100, #112 and #129 are closed by this decision.

## Alternatives considered

### Keep moving a scalar on a binding and a `dat` argument

Rejected. It is the current behaviour for two of the eight places a scalar is
read, while the other six copy it. A machine word has no identity: nothing is
released, nothing is shared, and a move protects nothing. Ada, the language of
most airborne software, passes a scalar as a value for the same reason.

### Move every scalar everywhere

Rejected. It is consistent, but every reuse of an `Int` in the standard
library, the examples and the downstream application would have to be written `copy(value: abs
x)`, and the resource rule above already removes the only danger a scalar move
guarded against.

### Copy an array of copy types implicitly

Rejected. An array is the largest aggregate in the language, and a hidden copy
of it is both the data-flow defect ADR-0124 removes and a hidden cost. The
written copy keeps every duplication visible.

## 2026-12-09: a value of a type parameter in a plain field (bug #238)

```actus
verb g[T](dat t: T) { erg x = G[T] { v: t, n: 1, }; erg y = G[T] { v: t, n: 2, }; }
verb h[T](dat x: G[T]) { erg a = x.v; }
```

`g` takes `t` as `dat` and is its owner. The struct literal hands `t` to the
plain field `v` of `x`, so `x` holds it from then on and `t` holds nothing; the
second literal has no participant left to take. REQ-OWN-0037 already says that
a field initializer and an assignment move a value of type `T`, but the
analyzer judged a plain field initializer and an assignment by the type of the
value and knew only struct, enum, pack, array and resource types as types that
move, so `t` stayed active. `h` owns `x` and takes its plain field `v` into a
new owner `a`; a plain field is part of its struct and not an owner of its own
(REQ-OWN-0020), so a struct-typed field in that place is `E1010`, but a field
of type `T` was read as a value. Both
programs passed `check`, and `build`, which analyzes each specialization again,
stopped with the internal error "semantic validation invariant violated" once
`T` was a struct.

[REQ-OWN-0083] Inside a generic verb a plain field of type `T` is judged like a
plain field of an aggregate type: an owning binding, an assignment, a
`return`, a struct field, an enum payload and a `dat` argument that take it
out of an owner are `E1010` (REQ-OWN-0020), and a read of it by value
through an `abs` view or an `ins` loan is the `E1010` or `E1082` of a value
read through a view (REQ-VIEW-0037). An `erg` field of type `T` moves out as
any `erg` field does (REQ-OWN-0022), and an `abs` read of the field observes
it. A const generic parameter is a number and is not judged.

Newly rejected: a generic verb that places one value of type `T` in two plain
struct fields, or assigns it to an owner, and uses it again is `E1005` at the
second use, whatever `T` is instantiated with; a generic verb that takes a plain
field of type `T` out of a generic struct is `E1010`. Both stopped `build` with
an internal error when `T` was a struct, and built when every instantiation was
a scalar. No program in the standard library, the examples or the downstream
application is affected. An element of type `T` read out of an array through a view is not
changed by this note.

## 2026-12-09: an element of a type parameter read through a view (bug #255)

```actus
verb first[T](abs xs: Array[T, 2]) -> T { return xs[0]; }
```

`first` observes `xs` (`abs`): it does not own the array and must leave every
element with its owner. `return xs[0]` hands an element to the caller as a new
owner. For an element of a struct type that is `E1010`: the view is not an
owner, so the value would be shared silently. For an element of type `T` the
analyzer read the element as a value, so `check` accepted the verb, and
`build` stopped with the internal error "semantic validation invariant
violated" once `T` was a struct. The generic body is checked once, for every
`T` (REQ-OWN-0037).

[REQ-OWN-0086] Inside a generic verb an element of type `T`, and a plain field
of type `T` of an element, read by value through an `abs` view is `E1010`, and
through an `ins` loan `E1082`, as for an element of a struct type
(REQ-VIEW-0037). The message offers no `copy(value: abs ..)`: the language has
no bound that makes `T` a copy type, and `copy` takes only a copy type
(REQ-COPY-0012). An `abs` read of the element observes it and stays accepted.

Newly rejected: such a read in a generic verb, whatever `T` is instantiated
with; a verb whose every instantiation was a scalar built before. No program in
the standard library, the examples, the documentation or the downstream
application is affected.
An element of type `T` moved out of an array the verb owns (`dat xs`) is not
changed by this note.

## 2026-12-09: an element of a type parameter moved out of an owned array (bug #257)

```actus
verb first[T](dat xs: Array[T, 2]) -> T { return xs[0]; }
```

`first` owns `xs` (`dat`), and the array owns its elements: it keeps them until
it ends and then releases every one of them (REQ-OWN-0056). `return xs[0]`
hands one element to the caller as a new owner, but moves of single elements
are not tracked, so the array would release it again. For an element of a
struct type that is `E1010`; for an element of type `T` the analyzer read the
element as a value, so `check` accepted the verb, and `build` stopped with the
internal error "semantic validation invariant violated" once `T` was a struct.
The generic body is checked once, for every `T` (REQ-OWN-0037).

[REQ-OWN-0087] Inside a generic verb an element of type `T`, and a plain field
of type `T` of an element, taken by value out of an array that an owner holds
is the `E1010` of a move out of an array element, as for an element of a struct
type (REQ-OWN-0031, REQ-OWN-0032). An `abs` read of the element observes it,
an assignment replaces it in place, and the whole array moves; all three stay
accepted.

Newly rejected: such a move in a generic verb, by a `return`, a binding, an
assignment, a struct field, an enum payload or a `dat` argument, whatever `T`
is instantiated with; a verb whose every instantiation was a scalar built
before. No program in the standard library, the examples, the documentation or
the downstream application is affected.

## 2026-12-10: a scalar argument writes no role (ADR-0151)

REQ-COPY-0019 says that a scalar stays usable after `abs`, `erg` and `dat`,
but a call of a verb still asked a scalar for its role: `n(value: v)` and
`n(value: 5)` for `abs value: Int` were `E1016`, and `n(value: dat 5)` was
`E1016` although it only reads the value. ADR-0151 makes the argument rule
follow this decision:

- a scalar argument needs no role for `abs`, `erg` or `dat`, and any of the
  three written roles reads it (REQ-COPY-0028);
- `ins` stays written (REQ-COPY-0029);
- a string literal given to `abs String` needs no role (REQ-COPY-0030). Since ADR-0156
  every `String` is a value and needs none (REQ-COPY-0034).

## 2026-12-10: a scalar view or loan is read as a value (bug #268)

```actus
verb n(abs value: Int) -> Int { return value; }
```

`value` is a number, not a participant: before the action the caller's binding
holds a word, the action reads a copy of it, and after the action the caller's
binding is unchanged (REQ-COPY-0019). The analyzer judged the binding by its
role alone and never looked at its type, in three places:

- `return value;` was `E1018` "borrow `value` cannot escape its scope";
- `erg y = value;` was `E1019`;
- `g(v: value)` for a `dat v: Int` parameter was `E1010`.

The same three checks rejected an `ins` binding of a scalar with `E1082`,
although the loan of a scalar returns to the caller when the call ends and
reading it copies the word.

[REQ-COPY-0031] A read by value of an `abs` or `ins` binding of a scalar type
is a copy of its word and is accepted wherever a scalar owner is:

- a `return`;
- the initializer of an owning binding;
- a `dat` argument.

This covers an `abs` or `ins` parameter and a local `abs y = ref x` of a
scalar. The caller's binding is unchanged; an `ins` parameter keeps writing
through to the caller's binding.

A binding of a type parameter `T` is not a scalar (REQ-OWN-0037), and a view
or loan of a struct, an enum, an array or a `Buffer` stays rejected as before. A
`String` stayed rejected too, until ADR-0156 made it a value (REQ-COPY-0034).

Newly accepted:

- `return value`, `erg y = value` and a `dat` argument for `abs value: Int`
  and `ins value: Int` (any scalar type);
- `return y` for `abs y = ref x` with `x: Int`.

No program that compiled before stops compiling. The example of
`docs/language/diagnostics/E1019.md`, an `erg` binding of an `abs Int`, now
compiles and uses an `abs Buffer` instead.
