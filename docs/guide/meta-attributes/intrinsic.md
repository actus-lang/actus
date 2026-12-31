# `meta intrinsic(...)`

`meta intrinsic("<name>")` marks a verb that the language performs itself. The
declaration has no body; it ends with `;`. Only the standard library writes it
(ADR-0134).

The standard library declares one intrinsic, `box` of
[`std::boxed`](../library/boxed/README.md):

```actus fragment
"""Builds a value in a block of its own and returns the owner of the block."""
meta effect("allocation")
meta intrinsic("box")
open verb box[T](dat value: T) -> Result[Boxed[T], BoxedError];
```

Why a declaration? An action that the language performs still has
participants, roles, a result and effects. Writing them as a signature lets a
caller read them where every other verb's are read: in the documentation, in
the editor and in the interface of the package. The call is written and
checked like the call of any verb. What the verb does is not written in
Actus, because only the language can do it: `box` writes a value directly into
a block that no frame holds.

## What is rejected

| Form | Code |
| --- | --- |
| a name that the language does not know | [`E0029`](../../language/diagnostics/E0029.md) |
| a body on an intrinsic verb | [`E0030`](../../language/diagnostics/E0030.md) |
| the attribute on anything but a verb of a module | [`E0008`](../../language/diagnostics/E0008.md) |
| the attribute outside the standard library | [`E1167`](../../language/diagnostics/E1167.md) |
| a signature that is not the action's | [`E1168`](../../language/diagnostics/E1168.md) |

A verb without a body and without the attribute is a syntax error (`E0003`).
