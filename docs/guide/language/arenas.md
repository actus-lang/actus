# Arenas and bounded placement

An `Arena[N]` is a bounded storage region for values that belong to
one arena owner. It is useful when a program needs several related values to
live together, such as nodes in a tree or a graph. They all end when the arena
ends, so the program needs no separate general-purpose heap for every placed
value.

`N` is a compile-time capacity for the arena storage. It is not the number of
objects that may be placed. Each placement consumes space according to the
value's native size and alignment, so two small values may fit where two larger
values do not.

## Creating an arena and placing a value

Create an arena with a fixed capacity and place a value into it:

```actus compiles
struct Node {
    value: Int,
}

verb main() -> Int {
    erg arena: Arena[64] = Arena[64]();
    erg first: Node = place(arena: ins arena, value: Node { value: 20, });
    erg second: Node = place(arena: ins arena, value: Node { value: 22, });
    return first.value + second.value;
}
```

`arena` owns the bounded storage. `place` constructs the value inside that
storage and returns an arena-backed value that can be used through normal
field access. The value is handed over: a participant is written with `dat`,
as in `place(arena: ins arena, value: dat node)`, and is moved by the call.
Placement does not make the arena an unbounded collection and
does not turn the program into a garbage-collected runtime.

A placement can also store a fixed aggregate:

```actus compiles
verb array_example() -> Int {
    erg arena: Arena[256] = Arena[256]();
    erg values: Array[Int, 2] = place(arena: ins arena,
        value: Array[Int, 2]()
    );
    values[1] = 7;
    return values[1];
}
```

The element must have a known native layout. Unsized or otherwise unsupported
values cannot be placed into a bounded arena because the compiler would not
know how much storage or alignment the placement requires.

## References and recursive data

A common arena use is a recursive value whose child links are optional
references to the same value type. The reference is represented in the type,
so the compiler can check the relationship between the node and the arena that
owns it:

```actus compiles
struct ListNode {
    value: Int,
    next: Option[abs ListNode],
}

verb sum(abs node: ListNode) -> Int {
    abs next = ref node.next;
    return node.value + case next {
        Option.Some(child) => sum(node: abs child),
        Option.None => 0,
    };
}

verb main() -> Int {
    erg arena: Arena[256] = Arena[256]();
    erg tail = place(arena: ins arena, value: ListNode {
        value: 30,
        next: Option[abs ListNode].None,
    });
    erg head = place(arena: ins arena, value: ListNode {
        value: 10,
        next: Option[abs ListNode].Some(tail),
    });
    abs root = ref head;
    return sum(node: abs root);
}
```

`Option[abs ListNode]` means that a link may be absent or may refer to another
node. `ref` creates a view for inspection. The view cannot outlive
the arena-backed value; it is not an independent owner. A link written
`Option[ListNode]`, without `abs`, would hold a whole node inside each node,
so its size would be infinite; the compiler rejects it with `E1044`.

The same pattern supports trees and graphs. For a tree, a node can contain two
optional child references:

```actus compiles
struct TreeNode {
    value: Int,
    abs left: Option[abs TreeNode],
    abs right: Option[abs TreeNode],
}
```

Use the ownership rules for [shared views](../ownership/abs.md),
[views and loans](../ownership/borrowing-and-loans.md), and
[cleanup](../ownership/cleanup-and-scope.md) when traversing these values.

## Arenas as parameters

A verb can place into an arena it receives. An `ins` parameter lends the
caller's arena for the call:

```actus compiles
struct Node {
    value: Int,
}

verb fill(ins held: Arena[64]) -> Int {
    erg first = place(arena: ins held, value: Node { value: 20, });
    erg second = place(arena: ins held, value: Node { value: 22, });
    return first.value + second.value;
}

verb main() -> Int {
    erg arena: Arena[64] = Arena[64]();
    return fill(held: ins arena);
}
```

A value placed in an `ins` arena belongs to the caller's arena, but the callee
cannot see how long the caller keeps it, so the value may not leave the call:
returning it, or storing it into another `ins` parameter, is rejected with
`E1077`. Return a result computed from it instead, or place into an arena the
verb owns. An `erg` or `dat` arena parameter is owned by the callee; it can be
returned whole to hand the arena back, and a value placed in it follows the
rules of a local arena.

Assigning a new arena to an arena binding (`arena = Arena[64]();`) releases the
arena it replaces: it empties the arena, so a loop can use one arena in every
turn. The values placed in it before have ended, and reading one is `E1079`.

```actus compiles
struct Node {
    value: Int,
}

verb main() -> Int {
    erg scratch = Arena[64]();
    erg total = 0;
    for erg turn: Int in 0..100 {
        erg node = place(arena: ins scratch, value: Node { value: turn, });
        total += node.value;
        scratch = Arena[64]();
    }
    return total;
}
```

A verb does not give an arena that it was lent with `ins` a new value: the
caller may still read what it placed there (`E1079`).

## Arenas stay in their verb

The storage of an arena that a verb creates, `Arena[N]()` in its body, is part
of that verb's frame. It ends when the verb returns, so the arena cannot
outlive the verb: returning it, alone or inside a value that holds it (a struct
that owns it, an enum payload or an array), or storing it into a place the
caller owns, such as an `ins` parameter or a field of one, is rejected with
`E1077`. The message names the arena, or the value that holds it, and says that
it is local to the verb.

```actus fails=E1077
struct Hv {
    erg arena: Arena[64],
}

verb make() -> Hv {
    return Hv { arena: Arena[64](), };
}

verb main() {
}
```

Only an arena the verb received as an `erg` or `dat` parameter, or a holder
received that way, can be handed back: it is the caller's storage, so the
caller gets it whole.

```actus compiles
struct Node {
    value: Int,
}

verb give(erg arena: Arena[64]) -> Arena[64] {
    return arena;
}

verb main() -> Int {
    erg arena: Arena[64] = Arena[64]();
    erg back: Arena[64] = give(arena: erg arena);
    erg node = place(arena: ins back, value: Node { value: 42, });
    return node.value;
}
```

Assigning a new arena to an `erg` or `dat` arena parameter replaces the
caller's storage with an arena of this verb, so the parameter can no longer be
returned. An `ins` arena parameter is not assigned: it goes back to the caller
with everything that the caller placed in it (`E1079`).

The storage of an arena that a turn of a loop makes is the same in every turn,
so such an arena, alone or in a value, is not stored in a place outside the loop
(`E1077`); `arena = Arena[N]();` is, because it empties the arena that is there.
An array constructor makes no arenas (`E1166`): its elements hold an
`Option` of them.

## When placed values end

Every value placed into an arena ends with the arena at the latest. When the
owner leaves scope, its storage is cleaned up as one bounded operation. A live
view cannot outlive that owner:

```actus fails=E1079
struct Node {
    value: Int,
}

verb view_outlives_arena() -> Int {
    erg arena: Arena[128] = Arena[128]();
    erg node = place(arena: ins arena, value: Node { value: 1, });
    abs view = ref node;
    drop(arena);
    return view.value;
}
```

The compiler rejects this program because `view` is still live when `arena` is
explicitly dropped (E1079). The same rule applies to every move of the arena: a
`dat` argument, `erg other = arena`, an assignment, or a struct field that
takes it. A view is live until the end of the block that holds it, so end the
view in its own block before the arena is moved or dropped:

```actus compiles
struct Node {
    value: Int,
}

verb view_in_scope() -> Int {
    erg arena: Arena[128] = Arena[128]();
    erg node = place(arena: ins arena, value: Node { value: 1, });
    erg seen: Int = 0;
    {
        abs view = ref node;
        seen = view.value;
    }
    drop(arena);
    return seen;
}
```

An arena is a resource with exactly one owner, so a field that receives it
moves it, and a field of an arena type is declared `erg` (`E1148` otherwise).
After `erg holder = Holder { held: arena, };` the name `arena` is moved, cannot
place or be dropped, and is not reset again at the end of its scope: only the
owner that is still live at the end of a scope releases the arena, exactly
once. The next section shows what the struct that took it can do.

A value placed in the arena, such as `node`, must not be read after the arena
was moved away, dropped or replaced. A placed value that is moved into a field,
a payload, an element or a verb is copied there, and the copy does not depend on
the arena; a name that it moves to, `erg y = x;`, is the same place and does.
Do not copy a reference into a separate
owner to bypass this check. A value that still has something to release,
such as a `Buffer`, ends before its arena does: `drop` it, or hand it on, before
the arena is dropped, replaced or given to a verb (`E1079`).

Arena cleanup is deterministic and follows Actus scope cleanup. It does not
scan the program for unreachable objects and does not reclaim individual nodes
through a tracing collector. If values must end independently of each other, give
each its own owner.

## Structs that hold an arena

A struct with an `erg` field of an arena type is an arena holder. It owns the
arena as a struct that holds a `Buffer` owns the buffer, so it can be built,
placed into, passed and released like any other owner:

```actus compiles
struct Node {
    value: Int,
}

struct Scene {
    erg nodes: Arena[256],
}

verb fill(dat scene: Scene) -> Int {
    erg first = place(arena: ins scene.nodes, value: Node { value: 20, });
    erg second = place(arena: ins scene.nodes, value: Node { value: 22, });
    return first.value + second.value;
}

verb main() -> Int {
    erg scene = Scene { nodes: Arena[256](), };
    return fill(scene: dat scene);
}
```

A value placed through the holder, `place(arena: ins scene.nodes, ...)`, belongs to the
holder, exactly as a value placed in a local arena belongs to that arena. The
rules of the arena apply to the holder:

- While a view of a placed value is live, the holder cannot be dropped, moved,
  assigned to, given to a `dat` parameter, or have its arena field moved out
  (`E1079`). A view in a block that has ended does not block the release.
- A placed value cannot be read once the holder is gone (`E1079` at the read).
- An arena that moves into a holder, as in `Scene { nodes: arena, }`, takes the
  values already placed in it along: they belong to the holder, which becomes
  the owner that keeps them readable.
- `dat scene`, `erg other = scene`, and a field or a payload that takes the
  holder move the holder with its provenance. The old name is moved and cannot
  place. An `ins` holder lends its arena for the call: the callee may place
  into `scene.nodes`, but a value placed there cannot be returned or stored
  into another `ins` parameter (`E1077`). An `abs` holder only reads, so placing
  into its arena is rejected as a mutation through a view (`E1051`).
- A field of the holder cannot hold a view of a value placed in the holder's own
  arena: the holder would contain a reference into storage that it releases
  itself (`E1149`). Hand the value over instead: `scene.first = node` copies it
  into the field, and the copy stays when the arena is emptied. In a literal,
  write the field that takes the copy before the one that takes the arena.

Placement works through a field path, so a holder inside a holder places with
`place(arena: ins outer.inner.nodes, ...)`. The release follows the usual order: the
holder's own drop contract (`perform Drop`) first, then its fields in reverse
order of declaration, with the arena field released in one bulk step. A struct
with an arena field cannot be `meta copy`, because an arena cannot be copied
(`E1146`).

## Capacity and failure

Placement consumes aligned space. When the next value cannot fit, the bounded
capacity contract is violated. Current native execution terminates rather than
silently growing the arena or returning an untracked allocation: an executable
reports `arena capacity exceeded` with the placement's source location and
exits with status 101, and freestanding code executes a deterministic native
trap (ADR-0117).

Choose `N` from the largest supported placement set, including alignment and
nested aggregate size. A successful semantic check proves that the type is
placeable; it does not prove that a particular runtime sequence will fit in
its chosen capacity.

## What an arena is not

An arena is not:

- a general-purpose heap;
- an unbounded dynamic collection;
- a garbage collector;
- a way to make a reference independent of its owner;
- permission to use raw operating-system pointers in Actus values.

It is a fixed, compiler-checked storage boundary with deterministic cleanup.
Keep the arena size, placed value layout, and the end of every view visible in the
API that uses it.

## Related reference material

- [Structs](structs.md) explains aggregate fields and construction.
- [Arrays and buffers](arrays-and-buffers.md) explains bounded inline storage.
- [Generics](generics.md) explains fixed compile-time parameters.
- [Ownership roles](../ownership/roles.md) explains `erg`, `abs`, `dat`, and
  `ins`.
- [Arena semantic tests](../../../tests/semantic/arenas.rs) and [native arena
  tests](../../../tests/arenas_cli.rs) are the executable language references.
