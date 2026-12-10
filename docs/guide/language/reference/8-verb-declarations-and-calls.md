# Complete reference details

This page preserves the complete technical detail for this source section. The shorter handbook pages explain the subject first in everyday language.

## 8. Verb declarations and calls

### 8.1 Ordinary verbs

```act
verb add(erg left: Int, erg right: Int) -> Int {
    return left + right;
}
```

Parameters have a role, a name, and a type. The return type follows `->`.
Named call arguments are preferred because they make ownership explicit:

```act
erg total = add(left: 2, right: 3);
```

### 8.2 Visibility

`open` makes a declaration eligible to cross a module facade:

```act
open verb public_checksum(abs packet: Buffer) -> Int {
    return checksum(packet: abs packet);
}
```

An unmarked declaration is private to its source/module boundary. `open` does
not mean “global”; the canonical facade still has to re-export a sibling
declaration.

### 8.3 The receiver is an ordinary argument

A verb, a role method and an intrinsic are called in one form,
`verb(name: ROLE value, ...)` (ADR-0134). The receiver is the participant of
the `self` parameter and is written like every other argument, with its role:

```act
erg written = write(self: ins writer, buffer: abs bytes)?;
```

The method spelling `writer.write(...)` does not call a verb; it is rejected
with `E1152`, and `actus check --format json` offers the rewrite to
`write(self: ins writer, ...)`. A call `name(self: ROLE x, ...)` resolves to
the verb or role method named `name` whose `self` parameter takes the type of
`x`. `self` is an ordinary parameter name, not a special receiver keyword, and
the dot keeps reading fields and naming enum variants (`Mode.Idle`).

An intrinsic checks the written role like any verb (REQ-OWN-0088):
`buffer_length`, `crc32`, `crc32_matches`, `validate_fixed_frame` and `copy`
observe their buffer or value (`buffer: abs data`), `append` is lent its buffer
(`handle: ins data`), and a console call observes the `String` or `Buffer` it
writes (`string: abs text`). Another written role, such as
`buffer_length(buffer: dat data)`, is rejected with `E1016`. A scalar argument
is a value and needs no role (`println(int: count)`); writing `ins` for it is
rejected, because no intrinsic updates the caller's binding.

### 8.4 Static and dynamic dispatch

Static dispatch is the default. A generic parameter bounded by a role is
resolved at compile time:

```act
verb write_all[Target: Writer](ins target: Target, abs bytes: Buffer) -> Result[Int, IoError] {
    return write(self: ins target, buffer: abs bytes);
}
```

A dynamic role value is written as the type of an `abs` parameter,
`abs writer: dynamic Writer` (ADR-0017); it is only observed, and any other
role on a dynamic parameter is rejected with `E1089`. Dynamic dispatch is an
explicit ABI/runtime boundary, not a reason to put backend-specific vtables in
the AST.
