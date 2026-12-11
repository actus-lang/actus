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

A participant writes its role at the call; a value does not (ADR-0151). A
participant is a binding, or a field or element of one, of a type that is not
a scalar: an owner, a view, a loan, a `Buffer`, a `String` binding, a struct,
an enum or an array. The call writes the role the parameter declares, and
without it the call is rejected with `E1016` (REQ-OWN-0089):

```act
erg length = measure(bytes: abs data);
```

A scalar is a value (ADR-0126). It needs no role for an `abs`, `erg` or `dat`
parameter, and a written `abs`, `erg` or `dat` only reads it: `add(left: 2,
right: count)`, `add(left: erg count, right: abs 3)` and `add(left: count + 1,
right: total)` all leave `count` as it was (REQ-COPY-0028). `ins` lends the
caller's binding for an update in place, so it stays written: `bump(value: ins
count)` (REQ-COPY-0029). A string literal given to an `abs String` parameter is
a value nobody owns and needs no role (REQ-COPY-0030). For a generic parameter
the type of the argument decides: `observe[Int](item: count)` needs no role,
and a value of a type parameter `T` writes its role (REQ-OWN-0091), unless
its bound is `Numeric`: then it is a value like a scalar (REQ-COPY-0032).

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

An intrinsic is called like any verb, and its participants write their roles
(REQ-OWN-0088, REQ-OWN-0090): `buffer_length`, `crc32`, `crc32_matches`,
`validate_fixed_frame` and `copy` observe their buffer or value (`buffer: abs
data`), `append` is lent its buffer (`handle: ins data`), and a console call
observes the `String` or `Buffer` binding it writes (`string: abs text`). The
participant written without its role, such as `buffer_length(buffer: data)`,
and another written role, such as `buffer_length(buffer: dat data)`, are
rejected with `E1016`; `actus fix` writes the declared role. A scalar argument
is a value and needs no role (`println(int: count)`, `copy(value: count)`);
writing `ins` for it is rejected, because no intrinsic updates the caller's
binding. A string literal needs no role either (`println(string: "done")`).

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
