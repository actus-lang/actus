# Structs and aggregates: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 9. Structs and aggregates

### 9.1 Struct declaration

```actus compiles
struct Point {
    x: Int,
    y: Int,
}
```

Fields may be value fields or ownership-role fields:

```actus compiles
struct PacketState {
    erg payload: Buffer,
    abs header: Buffer,
}
```

`erg` fields are owned mutable subresources and participate in aggregate
cleanup. `abs` fields are non-owning read-only views. `ins` fields are not
allowed. `dat` is used at operation boundaries, not as persistent field state.

### 9.2 Struct construction and access

```actus compiles
struct Point {
    x: Int,
    y: Int,
}

verb main() -> Int {
    erg point = Point { x: 10, y: 20, };
    erg x = point.x;
    point.x = x + 1;
    return point.x;
}
```

A move-only source in a struct literal field, whether the field is `erg` or a
plain value field, is moved into the new aggregate and cannot be used again.

Field access uses `.`. Field assignment is ownership-checked. Partial field
moves are tracked. Whole-struct assignment transfers ownership rather than
implicitly copying a resource-bearing aggregate.

### 9.3 Struct methods through `perform`

```actus compiles
role Writer {
    verb write(ins self: Self, abs bytes: Buffer) -> Int;
}

struct DeviceWriter {
    written: Int,
}

perform Writer for DeviceWriter {
    verb write(ins self: DeviceWriter, abs bytes: Buffer) -> Int {
        self.written += buffer_length(buffer: abs bytes);
        return self.written;
    }
}
```

The role declaration is the contract. The `perform` block supplies methods for
the target type. The implementation must satisfy parameter roles, types,
return types, visibility, and dispatch rules.
