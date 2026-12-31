# ADR-0014: Roles and Performance as Contract Abstractions

- Status: Accepted
- Date: 2026-09-23

## Context

Actus needs a contract abstraction for reusable behavior, generic bounds, and
future polymorphism. The terms `trait`, `impl`, and `interface` do not express
the language's role-based model and would introduce terminology that is
separate from `verb`, `erg`, `abs`, and `dat`.

The implementation model must also distinguish compile-time specialization
from runtime dispatch. Static dispatch is the default because it preserves
zero-cost abstractions and deterministic ownership analysis. Runtime dispatch,
when eventually supported, must be explicit and must not be implied by a
contract implementation.

## Decision

Actus adopts `role` and `perform` as its contract vocabulary.

### Role contracts

`role` declares a behavioral contract and its required verb signatures:

```act
role Writer {
    verb write(abs self: Self, abs bytes: Buffer) -> Int;
}
```

Role contracts may specify receiver roles. The receiver role is part of the
contract and follows the same ownership rules as ordinary calls.

### Compile-time performance

`perform Role for Type` supplies the compile-time realization of a role:

```act
perform Writer for File {
    verb write(abs self: File, abs bytes: Buffer) -> Int {
        return 0;
    }
}
```

`perform` is exclusively a static-dispatch mechanism. The compiler resolves
the selected performance, monomorphizes reachable generic instances, and
lowers the resulting direct calls. A `perform` declaration does not create a
runtime vtable or a fat pointer.

[REQ-TYPE-0028] A role is performed for a type once. A second `perform` of the
same role for the same type, written in the same file or in another module of
the program, is rejected at check with `E1156`; the message names the role, the
type and both places. A role and a type are the same by their identity
(ADR-0108), so two roles of one name in two modules, and two types of one name
in two modules, are different roles and types and may be performed together. A
performance of one instance of a generic type does not conflict with the
performance of another instance (`Pair[Int]`, `Pair[Bool]`); a `perform` cannot
name a type parameter, so no performance overlaps another.

[REQ-TYPE-0089] What a type argument holds is part of the type that a role is
performed for. `Hold[Page]` owns a page and `Hold[abs Page]` observes the page of
another owner, so they are two participants, and each may have a performance of a
role of its own (GitHub issue #383). A call, a role bound and a `dynamic` value find
the performance of the type that the participant has, and never the one of the other
type. The receiver of the performed method is written with that type too (`E1059`,
REQ-TYPE-0032): a method for `Hold[abs Page]` that is written with
`dat self: Hold[Page]` would hand over a page that its holder does not own. How the
participant itself takes part, as in `see(self: abs hold)`, is no part of its type.

```text
perform See for Hold[Page]     { verb see(abs self: Hold[Page]) -> Int { ... } }
perform See for Hold[abs Page] { verb see(abs self: Hold[abs Page]) -> Int { ... } }
    accepted; the second was E1156, a second performance for one type
see(self: abs seen);   seen: Hold[abs Page], See performed for it alone
    accepted; was E1069, no performance for the type
```

The same holds for a drop contract (REQ-CLEAN-0102): `perform Drop for Hold[Page]`
does not run at the end of a `Hold[abs Page]`, whose page has another owner.

[REQ-TYPE-0090] A performed method takes and gives what its role declares. Each
parameter and the result name the same type, and what the type arguments of that type
hold is the same at every depth: `Option[abs Page]` does not stand where the role
writes `Option[Page]`, nor the reverse (`E1059`, GitHub issue #388). A caller that
reaches the method through a role bound or a `dynamic` value knows the role alone. It
releases the page that `-> Option[Page]` gives it, so a method that gives a view of a
page there would have the page released twice; and it leaves the release of a page that
it hands over with `dat option: Option[Page]` to the method, so a method that only
observes it would lose the page.

```text
role Make { verb make(abs self: Self) -> Option[Page]; }
perform Make for Page { verb make(abs self: Page) -> Option[abs Page] { ... } }
    E1059; was accepted, and the page was released twice
```

[REQ-TYPE-0098] A `perform` block may hold a verb that its role does not declare. Its
parameters and its result name types as those of a free verb do, in a drop contract
too: a name that no declaration has is `E1023`, a generic type without its arguments is
`E1053`, and `Void`, `Arena` or `Array[Int, 0]` is what it is there (`E1141`, `E1076`,
`E1083`). A participant of a verb has a type, whoever declared the verb. `Self` stands
for the performer in a role; in the block the performer has its name. A verb that the
role declares has the types of the role, and its receiver is the performer: `perform See
for Void` stays accepted, so that `Void` can stand for a type parameter with the bound
`See`. The module that writes the block judges it. (Added 2026-12-27, GitHub issue #401: no type of such a verb
was judged. An unknown one passed the check and did not build.)

[REQ-TYPE-0101] `self` in a `perform` block is the performer, in every verb of the block. So a
verb that the role does not declare writes its `self`, whatever its role is, with the type that
the block is for, in a drop contract too; another type is `E1059`, as it is for a verb of the
role (REQ-TYPE-0032). `Hold[Page]` is another type than `Hold[abs Page]` (REQ-TYPE-0089). A
verb without `self` acts on no performer and stays accepted. (Added 2026-12-27, GitHub issue
#409: `verb more(abs self: Other)` in `perform See for Page` passed the check, and no call of
it did.)

[REQ-PARSE-0008] A verb of a `perform` block has no type parameters, like a verb of a role: a
`[` after its name is `E0003` at the `[`, in a drop contract and for the verb that the role
declares too. The block says what one performer does, and the call finds the verb by that
performer: `more(self: abs p)` names the participant and nothing else. A type that the caller
fills in belongs to no performer. An action over such a type is a free verb,
`verb more[T](abs page: Page, dat k: T)`, and a call names its type, `more[Int](..)`. (Added
2026-12-27, GitHub issue #411: such a verb passed the check, no call of it was accepted, and a
program that held one did not build.)

Argument from the model (added 2026-12-05, bug #191). In the action `speak`,
the participant `self` is the value of one type, taking part in the role `abs`.
The performance is the one definition of what the verb does to that
participant: it reads it and leaves it unchanged. Two definitions of one
action for one participant do not add up: the call would not say which one
runs, and the compiler would have to pick one, so the state of the participant
and the effects of the call would depend on a choice the author did not write.
Before this rule, two performances in one file passed the check and failed at
the link with a duplicate symbol, and a performance of a module and one of the
program for the same role and type passed the check and the module's definition
silently won.

### Role bounds

Generic constraints use role requirements:

```act
verb emit[T: Writer](abs item: T, abs bytes: Buffer) -> Int {
    return write(self: abs item, bytes: abs bytes);
}
```

The bound is checked during type resolution and monomorphization. It must not
silently change a call into runtime dispatch.

### Explicit dynamic dispatch

Runtime polymorphism uses the complete `dynamic` keyword and is separate from
`perform`. Its Alpha cross-unit ABI is defined by
[ADR-0017](ADR-0017-dynamic-role-abi-and-cross-unit-metadata.md):

```act
verb send(abs writer: dynamic Writer, abs bytes: Buffer) -> Int {
    return write(self: abs writer, bytes: abs bytes);
}
```

`abs dynamic Role` denotes an explicit borrowed role object represented by a
fat pointer. Its target-neutral logical layout is two pointer words in order:
`data_ptr` at word offset 0 and `vtable_ptr` at word offset 1. Each word uses
the selected target's native pointer width and alignment. The object therefore
has two pointer-word slots and does not own the data behind `data_ptr`.

The type checker accepts a dynamic parameter only with the `abs` access role,
requires the named role to exist, and requires every concrete argument type to
have a matching `perform Role for Type`. Dynamic arguments cannot transfer or
mutate ownership through the role object. `dynamic` is not an alias for
`perform`, and a role cannot become dynamic accidentally.

### 2026-12-09: the examples use the receiver form the parser accepts

The examples above first wrote the receiver without a type (`abs self`), the
return type after `:` and the call with a dot (`item.write(...)`); the parser
rejects all three (`E0003`), and ADR-0134 removed the dot call (`E1152`). They
are rewritten in the current forms, and the decision is unchanged.

In the action `write`, the participant `self` is the value that performs the
role. In a `role` declaration that value is any type that performs the role,
so the receiver is written `self: Self`, with its role (`abs self: Self`); this
is the canonical form in a role declaration. In a `perform Role for Type`
block the receiver is written with the concrete type, `abs self: File`, and
keeps the role the role declaration gives it: a performance of `abs self` that
took `erg self`, as the first example did, would change what the action does
to the participant. A call names the receiver like every other participant,
`write(self: abs item, bytes: abs bytes)`. The compiler still accepts a
concrete type in a role declaration; making that a diagnostic is separate
work, and its requirement identifier is assigned with it.

### 2026-12-10: a type written as the receiver of a role declaration is rejected (bug #262)

The action a role declares has one participant `self` that performs it, and
which type that is, is decided by each `perform`, not by the role. A role that
wrote `abs self: File` named one performer in the declaration of an action
every performer shares, and a `perform Writer for Socket` then performed an
action whose receiver was declared a `File`. Only `Self` says "the value that
performs this role"; the role stays on the receiver as before.

[REQ-TYPE-0032] The receiver `self` of a method of a `role` declaration is
written `self: Self`, with its role (`abs self: Self`, `ins self: Self`). A
type written there instead (`abs self: File`) is rejected with `E1163`, and the
message names the role, the method, the type written and the fix `self: Self`.
A `perform Role for Type` block writes the receiver with the type it is for, as
before. The standard library roles `fs::MetadataProvider` and `fs::Seeker`, the
examples, the tests and the diagnostic pages were moved to `self: Self` first;
every program that wrote a type there is now rejected.

Correction of 2026-12-11: the receiver that a `perform` writes was not compared
with the type that the block is for, so `perform Writer for File` could write
`abs self: Socket`, and a call through `dynamic Writer` then read a `File` as a
`Socket`. A `perform` that writes another type, or `Self`, is `E1059` at the
receiver, and the message names the type to write (REQ-TYPE-0032). A call of
such a method was already rejected with `E1025`, except through `dynamic`, so
newly rejected are the performances that no call reached, and the unsound calls
through `dynamic`.

## Static and Dynamic Dispatch Boundary

| Property | `perform Role for Type` | `abs dynamic Role` |
| --- | --- | --- |
| Resolution | Compile time | Runtime |
| Lowering | Direct monomorphized call | Fat pointer and vtable call |
| Runtime metadata | None required | Vtable/object metadata |
| Cost model | Zero-cost abstraction | Explicit indirection and dispatch cost |
| Ownership | Normal `erg`/`abs`/`dat` rules | Explicit borrowed dynamic object rules |
| Compatibility | Checked at compilation | Requires a defined dynamic ABI |

## Consequences

- Actus has one contract vocabulary aligned with its grammatical model.
- Static role performance remains predictable and suitable for low-level code.
- Generic bounds can be checked without introducing hidden runtime machinery.
- Dynamic dispatch remains available as a deliberate future extension.
- The compiler must maintain separate resolution and lowering paths for static
  performance and dynamic role objects.
- Dynamic role objects use the explicit Alpha ABI in ADR-0017. Cross-unit
  linking remains gated on `.actmeta` import/export validation, and C FFI
  interoperability still requires a separate adapter contract.

## Rejected Alternatives

- `trait` and `impl`: rejected because they import terminology and semantics
  from another language rather than naming Actus contracts directly.
- `interface`: rejected because it does not distinguish static realization from
  runtime dispatch.
- `dyn Role` as the dynamic marker: rejected in favor of the explicit,
  full-word `dynamic` keyword.

## Constraints

Role contracts must preserve Actus ownership and borrowing rules. `erg`
receivers may mutate owned state, `abs` receivers provide inspection, and
`dat` receivers consume ownership. Neither `role` nor `perform` permits
borrow escape, implicit ownership transfer, or a hidden cleanup policy.
