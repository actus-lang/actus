# Actus Lexical Map

Version: 0.1

Status: Accepted language map

This document separates the Actus compiler's implemented vocabulary from
accepted future design and planned diagnostics. A word is not an active
keyword merely because it appears in an ADR or roadmap.

## 1. Implemented Keywords

The current lexer recognizes these keywords and the parser or semantic layer
assigns them meaning:

| Area | Keywords |
| --- | --- |
| Declarations | `verb`, `struct`, `enum`, `role`, `perform`, `const`, `pack`, `serialize` |
| FFI and safety boundary | `extern`, `unsafe` |
| Ownership roles | `erg`, `abs`, `dat`, `ins` |
| Resource operations | `ref`, `drop` |
| Control flow | `return`, `loop`, `for`, `repeat`, `in`, `break`, `continue`, `if`, `else`, `case` |
| Modules and visibility | `import`, `open` |
| Dispatch and metadata | `dynamic`, `meta` |
| Conversion | `as` |
| Boolean and wildcard literals | `true`, `false`, `_` |

`if` and `else` choose between two blocks, as a statement or as a value.
`case` takes a value apart by pattern; `Pattern if condition => body` adds a
guard to an arm. `for` runs over a range or a bounded collection
([ADR-0061](../decisions/ADR-0061-bounded-for-iteration-contract.md)). The
lexer also recognizes the punctuation and operators, including `->`, `=>`,
relational and equality operators, arithmetic, logical, bitwise, shift, cast
(`as`), indexing, and field access with `.`.

Relational operators are `<`, `<=`, `>`, and `>=`. They bind below arithmetic
operators and produce `Bool`. The operands must belong to the same numeric
family: signed integers, unsigned integers (including `Usize`), or the same
floating-point width. Signed and unsigned values, or integers and floats, are
not implicitly converted for comparison.

`print(buffer: abs text)` is length-aware: it writes exactly the Buffer's live
length, including embedded zero bytes, and does not require a trailing null
terminator. String output retains its separate text ABI.

The complete implemented operator contract is documented in the
[operator reference](operators.md). `expr as Type` is an explicit checked
integer cast; it is not an implicit conversion. `Array[T, N]` and `Buffer`
indexing accept `Int`, `Usize`, and unsigned primitive integer indices.

`self` is an identifier. The participant that a verb of a `perform` block works
on is an ordinary parameter with a role.

## 2. Reserved and Future Vocabulary

These names belong to accepted designs that are not implemented. A program may
use them as ordinary names today:

| Name | Planned meaning | Design location |
| --- | --- | --- |
| `act` | Owned structured task creation | ADR-0005 |
| `join` | Consume and await an owned task | ADR-0005 |
| `detach` | Explicitly transfer task responsibility | ADR-0005 |

`actor` is not a language keyword. The future `std::actor` design is an
official library specification and must use ordinary Actus declarations.

## 3. Reserved Future Keywords

The following names are reserved for future language features and should not
be used in new language design:

```text
async  await  yield  spawn
static  pragma
```

`Self` names, inside a `role`, the type that performs the role. It is a type
name, not a keyword.

The current compiler has not yet rejected every reserved name as an
identifier. Adding that enforcement is a separate lexer/diagnostics change.

## 4. Words of Other Languages

These words are not Actus keywords. At the start of a declaration they are
`E0009`, "unknown keyword". For the loop words of other languages, such as
`while`, the message also shows the Actus loop forms. For the other words the
message does not name the Actus spelling yet:

| Word | Actus spelling |
| --- | --- |
| `pub` | Use `open` for visibility. |
| `use` | Use `import` for modules. |
| `fn`, `function`, `def` | Declare functions with `verb`. |
| `trait`, `interface` | Declare contracts with `role`. |
| `impl` | Use `perform` for a role realization. |
| `let`, `var` | Use `erg`, `abs`, or `dat` bindings. |
| `mut` | An `erg` binding may change its value; an `ins` parameter may change what it was lent. |
| `null`, `nil` | Actus is null-free; use `Option`. |

Inside a verb such a word is an ordinary name, and a statement that starts with
it is a syntax error.

## 5. Built-in Types

The built-in types are the integer types (`Int`, `Usize`, `i1` to `i128`, `u1`
to `u128`), `f32`, `f64`, `Bool`, `String`, `Buffer`, `Array[T, N]`,
`Option[T]` and `Result[T, E]`. [Types and literals](../guide/language/types-and-literals.md)
describes them. `Map` is a reserved type name without operations. `Char` and
`Unit` do not exist.

## Integer Literals

Decimal literals are digits only. Hexadecimal literals start with `0x` or `0X`
followed by at least one hex digit; the spelling (including digit case) is kept
by the formatter. Digit separators (`_`), binary (`0b`) and octal (`0o`) forms
do not exist.

An integer literal may carry a width suffix `i1`..`i128` or `u1`..`u128`,
written directly after the digits with no separator: `255u8`, `0xFFu8`,
`0x7Fi8`. The suffix fixes the literal's type and the value must fit that type
(`0x100u8` and `0xFFi8` are E1068, as are `256u8` and `255i8`). Because `f` is a
hex digit, hex literals take no float suffix and there are no hex floats:
`0x1f32` is the integer `0x1f32`. A hex literal with no digits (`0xu8`) or an
unknown suffix (`0x12G`, `0xFFu`) is E0026.

## Compatibility Rule

When a keyword, reserved name, banned-word diagnostic, or built-in type is
implemented, this map, the relevant roadmap item, tests, and user-facing
language documentation must be updated in the same logical change.
