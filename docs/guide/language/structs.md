# Structs and aggregate values

A `struct` combines named fields into one typed value. Use it when the fields
belong together as one record: a configuration, a state object, a protocol
model, or a node in a data structure.

A struct describes the value's fields. It does not by itself allocate a heap
object or define a serialization format. Use [`pack`](packs.md) when byte
positions and endianness are part of the contract.

A value that is too large for the frame of a verb lives in a block that a
`Boxed[T]` owns; its fields are read and assigned through the box. See
[`std::boxed`](../library/boxed/README.md).

## Declaring and constructing a struct

Fields use ordinary Actus types. Ownership roles are written on fields that
carry an ownership or view contract; scalar fields usually need no role marker:

```actus compiles
struct Point {
    x: u32,
    y: u32,
}

verb main() -> Int {
    erg point: Point = Point {
        x: 10u32,
        y: 20u32,
    };
    point.x += 1u32;
    return point.x as Int;
}
```

A struct literal names its fields. Construction requires the fields needed by
the declared type, and field expressions must have compatible types. Access
uses `.`, including access through nested structs and indexed aggregate values.

## Field roles

A field that owns a resource can be declared with `erg`. An `abs` field keeps a
read-only view and does not own the value it refers to. `ins` is a temporary
call-scoped loan and is not a persistent struct-field role. `dat` describes a
transfer at an operation boundary rather than a stored field:

```actus compiles
struct PacketState {
    erg payload: Buffer,
    abs header: Buffer,
}
```

The owner of `payload` is responsible for its cleanup through the containing
struct. `header` can be inspected through the struct but cannot be mutated or
freed through that view. See [ownership roles](../ownership/roles.md) for the
full role rules.

The type of an `abs` field must be one that can be viewed. A scalar (`Int`,
`Bool`, `Usize`, a fixed-width integer or a float) has no view, so
`abs held: Int` is rejected with `E1147`; declare a plain field (`held: Int`),
which copies the value.

An `abs` field observes a value that another owner keeps, so its value cannot
be a fresh owner: `Held { b: make() }`, `Held { b: Buffer[3] }`, or an `if` or
`case` with a branch that makes a new buffer (a branch whose value is a `?`
included), is rejected with `E1160`. No
participant would own that buffer, so nothing would release it. Bind the value
to an `erg` binding first and let the field observe it:
`erg buffer = make(); erg held = Held { b: buffer };`. A value of a type that
owns no resource, such as a struct of plain fields or one whose fields are all
`abs`, is accepted.

## Mutation, views, and field moves

An `erg` owner can mutate its fields. An `abs` view can read fields but cannot
mutate them:

```actus compiles
struct Point {
    x: u32,
    y: u32,
}

verb read_point(abs point: Point) -> u32 {
    return point.x + point.y;
}

verb update_point(ins point: Point) {
    point.x += 1u32;
}
```

Passing a struct with `ins` lends the existing owner for the duration of the
call. The caller keeps the owner after the call and observes the mutation.
Passing a field to a `dat` parameter moves that field out of the aggregate:

```actus compiles
struct Outer {
    erg first: Buffer,
    erg second: Buffer,
}

verb consume(dat value: Buffer) {
    drop(value);
}

verb use_one_field() -> Int {
    erg outer: Outer = Outer {
        first: Buffer[1],
        second: Buffer[2],
    };
    consume(value: dat outer.first);
    consume(value: dat outer.second);
    return 0;
}
```

The move is tracked at the field place. It is not an implicit byte copy. A
resource-bearing field cannot be used again after it has moved, while unrelated
fields retain their own ownership state.

Whole-struct assignment and transfer follow the same ownership rules. A
resource-bearing aggregate is not silently duplicated just because its fields
are laid out together.

## Structs are moved, not copied

A struct is never duplicated implicitly (ADR-0124). A binding, an assignment,
a struct field initializer, an enum payload, an `erg` or `dat` argument and a
return move the struct, whether it holds a resource or only plain data, and the
source cannot be used again:

```actus fails=E1005
struct Header {
    length: u16,
}

verb main() {
    erg first = Header { length: 4u16, };
    erg second = first;
    print(int: first.length);
}
```

Reading does not move. A field read such as `first.length`, a comparison and an
`abs` argument leave the source usable. A struct that holds only plain data can
declare [`meta copy`](../meta-attributes/copy.md) and be duplicated by a written
`copy(value: abs x)`; the declaration is rejected with `E1146` when a field is a
`Buffer`, an `Arena`, a view or a type that is not itself a copy type:

```actus compiles
meta copy
struct Header {
    length: u16,
}

verb main() {
    erg first = Header { length: 4u16, };
    erg second = copy(value: abs first);
    println(int: first.length);
}
```

## Fields that receive a resource

A field without a role is a value field, but a value that is not copyable is
never duplicated by a struct literal. A `Buffer`, an `Arena[N]`, a struct or an
enum that is written into a field is moved into the new aggregate, exactly as
for an `erg` field, and the source binding cannot be used again:

```actus fails=E1005
struct Holder {
    held: Buffer,
}

verb main() {
    erg data: Buffer = Buffer[4];
    erg holder = Holder { held: data, };
    append(handle: ins data, byte: 1u8);
}
```

Scalars are the exception: a scalar source stays readable because it is plain
data. A value field cannot be moved out of its struct again: only an `erg` field
is a movable place, so `Holder { held: other.held, }` is accepted when
`other.held` is declared `erg` and rejected when it is a plain field. Declare
the field `erg` when the aggregate should hand its resource on.

An `abs` field is a view of its source, so the source is frozen until the end
of the block that builds the struct. Within that block it can be read but not
moved, dropped, or changed:

```actus fails=E1009
struct Header {
    abs bytes: Buffer,
}

verb main() {
    erg data: Buffer = Buffer[4];
    erg header = Header { bytes: data, };
    drop(data);
}
```

A call whose result can hold a view freezes its `abs` arguments the same way,
because the callee may return a holder of any of them. The source stays frozen
until the end of the block that receives the result; a result that cannot hold
a view, such as an `Int`, freezes nothing:

```actus fails=E1009
struct Header {
    abs bytes: Buffer,
}

verb open_header(abs source: Buffer) -> Header {
    return Header { bytes: source, };
}

verb main() {
    erg data: Buffer = Buffer[4];
    erg header = open_header(source: abs data);
    drop(data);
}
```

A holder that no binding, field or element receives is a temporary, and its
views end with it: after the call that takes it with `dat` or `erg`, when that
call returns nothing that can hold a view, after the read of a number or a
`Bool` through it, or at the end of the statement that discards it. The source
can change after that:

```actus compiles
struct Header {
    abs bytes: Buffer,
}

verb measure(dat header: Header) -> Int {
    return buffer_length(buffer: abs header.bytes);
}

verb main() {
    erg data: Buffer = Buffer[4];
    println(int: measure(header: dat Header { bytes: data, }));
    append(handle: ins data, byte: 1u8);
    erg first = Header { bytes: data, }.bytes[0];
    data[0] = first + 1;
}
```

An owner that is taken out of a temporary holds only the views that its own type
can hold. The rest of the temporary ends after the read, with its views:

```actus compiles
struct Section {
    abs bytes: Buffer,
    erg title: Buffer,
}

verb section(abs bytes: Buffer) -> Section {
    return Section { bytes: bytes, title: Buffer[8], };
}

verb main() {
    erg data: Buffer = Buffer[4];
    erg title = section(bytes: abs data).title;
    data[0] = 1u8;
    drop(title);
}
```

A struct that holds a view can leave a verb with `return` only when every view in
it comes from an `abs` parameter of that verb, or was held by a participant that
the caller gave. An `ins` parameter goes back with what it came with, so what is
stored in it holds no other view. A view of a local, of an owned parameter or
of a temporary would dangle after the return, so it is rejected with `E1018`.
The same holds for an `Option`, a `Result` or an enum payload that holds a view,
for a struct nested in another struct, and for a struct that is first stored in
a binding:

```actus fails=E1018
struct Header {
    abs bytes: Buffer,
}

verb open_header() -> Header {
    erg data: Buffer = Buffer[4];
    erg header = Header { bytes: data, };
    return header;
}

verb main() {
}
```

```actus compiles
struct Header {
    abs bytes: Buffer,
}

verb open_header(abs source: Buffer) -> Header {
    return Header { bytes: source, };
}

verb main() {
}
```

An `abs` field can observe a participant that was lent with `ins` while the verb
runs. A value that leaves the verb holds no view of it. Assigning a
resource (a buffer, an arena, or a type that holds one) to a field or an array
element moves it out of the source binding. Plain data keeps value semantics.

## Cleanup and custom drop behavior

Struct cleanup is planned at scope boundaries and on return or error paths. If
a type has a `Drop` performance implementation, the compiler uses its
`ins` receiver as the deterministic cleanup operation:

```actus compiles
struct Counter {
    value: Int,
}

perform Drop for Counter {
    verb drop(ins self: Counter) {
        print(int: self.value);
    }
}
```

A contract belongs to the one type it names. For a generic struct,
`perform Drop for Row[Int]` runs at the end of a `Row[Int]` and not at the end of
a `Row[Bool]`; each instance may have a contract of its own. The same holds for
`Row[Page]`, which owns its page, and `Row[abs Page]`, which observes the page of
another owner. A second contract for one type is rejected (`E1156`). The type is
judged as for a performance of any other role: `perform Drop for Row[T]` names no
type (`E1023`), and neither does `perform Drop for Row` (`E1053`).

The receiver must be exclusive. The compiler rejects dropping an owner while
it is frozen by an `abs` view or while it is lent to an `ins` call. If the
owner is transferred through `dat`, the original binding is removed from its
cleanup plan because the callee now owns it.

Do not call `drop` to bypass a live view or loan. End the view or loan first,
or change the operation so that the owner lives long enough.

## Generic structs

A struct can be parameterized by a type or a bounded compile-time value:

```actus compiles
struct Box[T] {
    erg item: T,
    label: Int,
}

verb main() -> Int {
    erg boxed: Box[Int] = Box[Int] {
        item: 41,
        label: 1,
    };
    return boxed.item + boxed.label;
}
```

`Box[Int]` and `Box[Option[Int]]` are separate checked instantiations. The
compiler validates their field types and layout before native lowering. A
const-generic struct uses the declared domain, such as `N: Usize`, and the
concrete argument must satisfy that domain before it is used in an `Array` or
other fixed layout.

Generic parameters do not erase ownership. If `T` contains an owned resource,
its containing struct still follows normal move and cleanup rules.

## Structs in arenas

Structs with a known native layout can be placed in an `Arena[N]`. Recursive
structures commonly use `Option[abs Node]` fields for child links. The arena
is the owner of the placed values; a view cannot outlive the arena
owner. See [arenas and bounded placement](arenas.md) for placement, capacity,
and the end of views.

## Roles and `perform`

A `role` declares a callable contract. A `perform` block supplies that
contract for a concrete struct:

```actus compiles
role Writer {
    verb write(abs self: Self) -> Int;
}

struct File {
    value: Int,
}

perform Writer for File {
    verb write(abs self: File) -> Int {
        return self.value;
    }
}
```

The implementation must match the role method's name, receiver role,
parameter types, parameter roles, return type, and failure type. Static
performance dispatch is selected from the concrete type. A role implementation
does not grant permission to mutate through an `abs` receiver.

Public roles and performances must be reachable through the canonical module
facade and must carry the required Actus documentation blocks. Keep module
visibility separate from struct layout; making a type `open` does not change
its ownership semantics.

## What a struct does not provide

A struct does not automatically provide:

- a serialized byte layout;
- a dynamic collection or unbounded capacity;
- garbage collection;
- implicit copying of the struct or of its fields (`meta copy` allows a written
  `copy(value: abs x)` only);
- permission to use a field after it has moved.

Use the type, ownership role, `pack`, `Array`, or `Arena` contract that matches
the actual requirement.

## Related reference material

- [Struct reference](reference/9-structs-and-aggregates.md) gives the compact
  syntax and aggregate rules.
- [Ownership roles](../ownership/roles.md) explains field and parameter roles.
- [Cleanup and scope](../ownership/cleanup-and-scope.md) explains deterministic
  destruction.
- [Generics](generics.md) explains type and const-generic parameters.
- [Arena placement](arenas.md) explains bounded recursive structures.
