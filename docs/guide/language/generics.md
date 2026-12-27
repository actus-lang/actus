# Generic types and verbs

Generics let one declaration describe several explicitly checked concrete
instances. Actus supports generic structs, enums, verbs, and selected
standard-library types. A generic declaration is not an untyped template: each
use is checked for arity, argument kinds, ownership, layout, and role bounds.

## Type parameters

A type parameter is written in square brackets after the declaration name:

```actus compiles
struct Box[T] {
    erg item: T,
    label: Int,
}

verb identity[T](erg item: T) -> T {
    return item;
}

verb main() -> Int {
    erg boxed: Box[Int] = Box[Int] {
        item: 41,
        label: 1,
    };
    return identity[Int](item: boxed.item) + boxed.label;
}
```

`Box[Int]` is a concrete type. `Box[Option[Int]]` is another concrete type,
with its own field layout and ownership behavior. The compiler does not treat
`Box[Int]` and `Box[u32]` as interchangeable merely because both arguments are
integer-like.

The number and kind of arguments must match the declaration. Missing, extra, or
misordered arguments are rejected before native lowering. Generic parameters
are scoped to the declaration where they are introduced; a parameter from one
verb or type cannot be used by another declaration unless it declares its own
parameter.

Generic enums and results keep their typed payloads:

```actus compiles
verb make_result[T](erg value: T) -> Result[T, Int] {
    return Result[T, Int].Ok(value);
}
```

Pattern matching still handles the concrete enum variants and preserves the
normal ownership rules for the extracted payload.

The name of a type parameter is the name of nothing else in the language:
`verb larger[Usize](...)` is rejected with `E0031`, because `Usize` in the
signature would stand for two types at once. This holds for a parameter that
stands for a constant too.

A type argument may be an `abs` view, as in `Option[abs Buffer]`, only when
the argument can be viewed. A scalar is a value and has no view, so
`Option[abs Int]` is rejected with `E1147`; write `Option[Int]`. The same
applies when a declaration such as `struct Box[T] { abs item: Option[abs T], }`
is instantiated with a scalar, as in `Box[Int]`.

## Ownership in generic code

A generic parameter does not erase ownership. The role on a parameter remains
part of the instantiated call contract:

```actus compiles
verb consume[T](dat value: T) -> T {
    return value;
}
```

When `T` is specialized with an owning type, the call transfers that value. A
generic function cannot hide a move, a view, or a loan behind the type
parameter. Nested generic calls are checked after their concrete arguments are
known and before native code is emitted.

A verb with type parameters is a free verb. A verb of a `role` or of a `perform` block belongs
to its performer and has none (`E0003` at the `[`).

When `T` is a view, as in `consume[abs Page]`, the parameter takes a view and no
owner: the callee would not release a page that it only observes. An owner given
to it, `consume[abs Page](value: dat page)`, is rejected with `E1025`. Hand the
page over with `consume[Page]`, or let a verb observe it through a parameter
`abs value: T`.

A verb that hands its participant on needs one that it owns. This verb takes a
page out of the option and hands it to `consume`:

```actus compiles
verb consume[T](dat value: T) -> Int {
    return 1;
}

verb unpack[T](dat held: Option[T]) -> Int {
    return case dat held {
        Option.Some(value) => consume(value: dat value),
        Option.None => 0,
    };
}
```

`unpack[Page]` is right. With `unpack[abs Page]` the option holds a view, and
`unpack` has no page that it could hand over, so the call is rejected with
`E1025`. So it is when `unpack` binds the value, `erg page = value;`, assigns it,
drops it, returns it, lends it with `ins` or stores it in a field that is written
with `erg`: each of these needs an owner. This is also found when `unpack` hands
the option to another generic verb that does it. A verb that only observes,
`look(value: abs value)`, takes both.

The same applies to generic fields. If `T` is a `Buffer`, a `Box[T]` contains
an owned resource and follows normal cleanup. If `T` is a scalar, cleanup has
no resource to release. If `T` is `abs Page`, the field observes, as a field that is
written `abs value: Page` does. It takes an owner or a view, freezes the owner while
the holder lives, and releases nothing:

```actus compiles
struct Page {
    text: Buffer,
}

struct Cell[T] {
    value: T,
}

verb main() {
    erg page = Page { text: Buffer[4], };
    if true {
        erg cell = Cell[abs Page] { value: page, };
        println(int: buffer_length(buffer: abs cell.value.text));
    }
    append(handle: ins page.text, byte: 7u8);
}
```

The page stays with its owner, so no verb takes it out of the cell: `dat cell.value`
and `erg cell.value` are both `E1010` (REQ-OWN-0135). `abs cell.value` observes it.

## Values of a type parameter

A value of type `T` is a participant: `T` can be a type that owns a resource, so
it is not read out of a view, and it writes its role at a call. With the bound
`Numeric` only a number can be given for `T`, and a number is a value. It is
read, returned and stored like an `Int`, also out of a view, an element or a
payload:

```actus compiles
struct Cell[T] {
    value: T,
}

verb get[T: Numeric](abs cell: Cell[T]) -> T {
    return cell.value;
}

verb at[T: Numeric, N: Usize](abs items: Array[T, N], erg index: Int) -> T {
    return items[index];
}

verb main() -> Int {
    erg cell = Cell[Int] { value: 7, };
    return get(cell: abs cell);
}
```

Without the bound, `return cell.value;` is `E1010`: the verb would take out of
the view what the view does not own. Return a view instead,
`-> abs T` with `return ref cell.value;`.

## Const-generic parameters

A const parameter represents a compile-time bounded number rather than a type
or a mutable runtime binding. The current supported domain is `Usize`:

```actus compiles
struct Cell {
    erg charge: u8,
}

struct Fabric[N: Usize] {
    erg cells: Array[Cell, N],
}

verb main() -> Int {
    erg fabric: Fabric[2] = Fabric[2] {
        cells: Array[Cell, 2](),
    };
    fabric.cells[0].charge = 41u8;
    return fabric.cells[0].charge as Int + 1;
}
```

The concrete value is part of the type identity and layout. `Fabric[2]` and
`Fabric[256]` are different specialized types. The compiler resolves the
argument before semantic layout and native lowering.

A const parameter can also be used inside a generic verb as a compile-time
expression value:

```actus compiles
verb capacity[N: Usize]() -> u32 {
    if 0u32 < (N as u32) {
        return N as u32;
    }
    return 0u32;
}

verb main() -> Int {
    return capacity[4]() as Int;
}
```

The value may participate in supported casts, comparisons, arithmetic,
conditions, indexing, and nested generic calls after specialization. It does
not become mutable runtime storage.

The argument of a const parameter is a literal that a `Usize` holds, 0
included, or an already-declared const parameter. A parameter that is the
capacity of an array does not take 0, because an array has an element or more
([`E1083`](../../language/diagnostics/E1083.md)). The compiler rejects negative or
overflowing values, runtime expressions, type applications, and
role-qualified arguments in the const position. Do not assume arbitrary
constant arithmetic or every compile-time context is supported just because
`N` is available inside a generic body.

## Role bounds and static dispatch

A type parameter can require one or more declared roles:

```actus compiles
struct Input {
    state: Int,
}

role Reader {
    verb read(abs self: Self, ins buffer: Buffer) -> Int;
}

struct Adapter[Source: Reader] {
    erg source: Source,
    erg buffer: Buffer,
}

verb refill[Source: Reader](ins adapter: Adapter[Source]) -> Int {
    return read(self: abs adapter.source, buffer: ins adapter.buffer);
}
```

The concrete type must provide a matching `perform` implementation for every
required role. Multiple bounds use `+`:

```actus compiles
role Reader {
    verb read(ins self: Self) -> Int;
}

role Serializable {
    verb encode(abs self: Self) -> Int;
}

verb encode[T: Reader + Serializable](abs value: T) -> Int {
    return 0;
}
```

A role is performed for one instance of a generic type. An instance that observes,
`Cell[abs Page]`, is another type than `Cell[Page]`, so each has a performance of its
own, and a call takes the one of the type that its participant has:

```actus compiles
struct Page {
    size: Int,
}

struct Cell[T] {
    value: T,
}

role Sized {
    verb size(abs self: Self) -> Int;
}

perform Sized for Cell[Page] {
    verb size(abs self: Cell[Page]) -> Int {
        return self.value.size;
    }
}

perform Sized for Cell[abs Page] {
    verb size(abs self: Cell[abs Page]) -> Int {
        return 0;
    }
}

verb main() {
    erg page = Page { size: 4, };
    erg seen = Cell[abs Page] { value: page, };
    erg kept = Cell[Page] { value: Page { size: 8, }, };
    println(int: size(self: abs seen) + size(self: abs kept));
}
```

Role bounds are simple declared role names. An applied role such as
`Reader[Int]` is not a valid bound. Dispatch is primarily static: the compiler
selects the concrete implementation during specialization and creates a
deterministic native call boundary. A bound only says which role the type
performs; there are no associated types, no specialization by the program, and
no generic metaprogramming.

## Fixed-layout generic values

A generic type may contain arrays, packs, and other fixed-size aggregates. A
specialization is valid only when all concrete fields have a known native
layout. APIs that require fixed storage, such as a region element or an array
slot, reject unsized or unsupported specializations during semantic analysis.

A generic declaration may defer some validation until specialization. This is
useful for a generic region or aggregate, but it does not weaken the final
layout check. Every concrete instantiation must still satisfy its target type
contract.

## Common generic errors

| Error | Meaning | Correction |
| --- | --- | --- |
| Generic arity mismatch | The number of supplied arguments is wrong. | Supply exactly the declared arguments. |
| Unknown type parameter | A parameter is used outside its declaration. | Declare it on the current type or verb. |
| Const constraint mismatch | The const argument is not a number that a `Usize` holds. | Use a supported compile-time argument. |
| Role constraint mismatch | The concrete type has no required `perform`. | Add the matching implementation or use another type. |
| Type mismatch | Two concrete applications are distinct types. | Use the exact specialization required by the callee. |
| Invalid fixed layout | A specialization contains an unsupported or unsized value. | Use a fixed-size element or change the API boundary. |

## What generics do not provide

Actus generics do not provide implicit runtime reflection, unbounded
metaprogramming, dynamic allocation, or automatic conversion between
specializations. Keep capacity, ownership, role bounds, and ABI behavior
visible in the generic declaration.

## Related reference material

- [Types reference](reference/6-types.md) contains the complete generic and
  const-generic contract.
- [Structs](structs.md) explains generic aggregate fields and cleanup.
- [Ownership roles](../ownership/roles.md) explains roles preserved through
  specialization.
- [Roles and `perform`](reference/18-roles-and-performance-implementations.md)
  explains the implementation boundary.
- [Arena placement](arenas.md) explains fixed-layout generic values in bounded
  storage.
