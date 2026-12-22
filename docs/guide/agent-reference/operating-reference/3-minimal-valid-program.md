# Complete reference details

This page preserves the complete technical detail for this source section. The shorter handbook pages explain the subject first in everyday language.

## 3. Minimal valid program

Hosted Alpha applications use a `main` entry verb. The current hosted entry
contract is an integer-returning main for application execution, although a
`Void` verb is also a valid language declaration and is useful for helpers and
runtime-profile examples.

```act
verb main() -> Int {
    return 0;
}
```

A source file may contain multiple verbs. The configured package entry is
selected by `Actus.toml`; hosted executable workflows currently require the
configured entry name to be `main`.

A verb that declares `Void`, or no result, hands nothing to its caller. It has
no `return` and ends at the end of its body (ADR-0152); a `return` in it is
`E1172`:

```act
verb initialize() -> Void {
}
```

For a statement-only helper, omitting the return type means the same. When
adding new code, prefer an explicit `-> Void` when the public contract should
be obvious. To run only part of the body, choose it with `if` and `else`.
