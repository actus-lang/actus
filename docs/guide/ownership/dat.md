# `dat`: terminal ownership transfer

`dat` transfers ownership to the callee. The caller cannot use the transferred
binding as its previous owner after the call.

```actus compiles
verb consume(dat message: Buffer) -> Int {
    return buffer_length(buffer: abs message);
}

verb main() -> Int {
    erg message = Buffer[16];
    append(handle: ins message, byte: 7u8);
    return consume(message: dat message);
}
```

Use `dat` when the callee becomes responsible for the resource from there on or
when the operation intentionally consumes it. The compiler tracks
the move through normal and error paths and schedules cleanup at the new owner.

A value that is produced at the call needs no binding first (ADR-0129): a
struct, pack or enum literal, a call whose declared result is owned and
`copy(value: abs x)` are accepted as a `dat` argument, and the callee owns the
value. A view, such as `ref x` or a call that returns `abs`, is rejected with
`E1010`, and the message names the construct.

```actus compiles
struct Packet {
    erg body: Buffer,
}

verb send(dat packet: Packet) {
    drop(packet);
}

verb main() {
    send(packet: dat Packet { body: Buffer[4], });
}
```

Do not use `dat` merely to avoid writing an `abs` or `ins` contract. If the
callee only reads or temporarily mutates the value, choose the corresponding
non-terminal role.
