# `meta must_use(...)`

`meta must_use("reason")` marks a verb result as requiring an explicit use at
the call site. The reason is part of the compiler diagnostic and must be a
non-empty string.

```actus compiles
import { open std::io };

meta must_use("the caller must inspect the write status")
meta effect("filesystem", "blocking")
open verb write_frame(abs frame: Buffer) -> Result[Int, IoError] {
    return write(buffer: abs frame);
}
```

Ignoring a marked result as a standalone expression is rejected:

```actus fails=E1120
meta must_use("the caller must inspect the write status")
verb write_frame(abs frame: Buffer) -> Int {
    return buffer_length(buffer: abs frame);
}

verb main() {
    erg frame = Buffer[8];
    write_frame(frame: abs frame);
}
```

The result is consumed when it is returned, assigned to a binding, passed as
an argument, used by an operator, or explicitly propagated with `?`.
Parentheses alone do not consume it. Each nested statement is checked
independently, so a call inside a conditional block cannot bypass the
contract. `must_use` does not insert runtime code, change ownership roles, or
make a result implicitly copied.

Role methods may carry the same metadata. Every `perform` implementation must
repeat the exact `must_use` contract declared by the role method. Dynamic and
generic role dispatch preserve the contract at the call site.

## `Result` and `Option` are must-use

Every `Result[T, E]` and every `Option[T]` is must-use without a marker: a
`Result` carries an error and an `Option` may hold no value, so a call that
returns one and stands alone as a statement is `E1120`, with a reason built into
the compiler (ADR-0090).

```actus fails=E1120
enum ReadError {
    Failed,
}

verb read_value() -> Result[Int, ReadError] {
    return Ok(7);
}

verb main() {
    read_value();
}
```

The tail of an arm of a `case` or an `if` whose value is used is that value
and is not a discard. The tail of an arm of a `case` or an `if`
that is a statement is a discard.

Handle the value with `?` when the verb can return the error, with a `case`, or
end it on purpose with `drop`, which accepts a fresh value, such as a call, and
releases it like the drop of a binding:

```actus compiles
enum ReadError {
    Failed,
}

verb read_value() -> Result[Int, ReadError] {
    return Ok(7);
}

verb read_twice() -> Result[Int, ReadError] {
    erg value = read_value()?;
    drop(read_value());
    return Ok(value);
}
```

`actus check --format json` offers the first two as `review` fixes
and `actus fix` lists them without applying them.

## Contract

- The form is `meta must_use("non-empty reason")`.
- It attaches to an ordinary or external verb with a return type.
- It is rejected on a verb without a return value.
- It may be used on imported external declarations so the contract remains
  visible to consumers.
- Duplicate `must_use` attributes on one declaration are rejected.
- The diagnostic is a semantic error at the ignored call site.
- The reason is documentation for the caller; it is not executable code.
- Formatter and LSP output preserve the metadata and its reason.
- Operator operands, `?`, field/index receivers, and dispatch receivers count
  as value-consuming contexts; grouping alone does not.
- Role implementations must preserve the declaration contract and report
  `E1123` when they add or omit `must_use`.

The compiler checks direct calls, method and role dispatch, imported and
external signatures, generic substitutions, nested expression contexts, and
role implementation parity. It does not infer `must_use` from arbitrary
user-defined conventions; the declaration is the explicit source of the
contract.
