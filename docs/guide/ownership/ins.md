# `ins`: exclusive call-scoped loan

`ins` gives a callee exclusive mutable access to an existing owner for the
call. The owner is restored when the call returns, including a typed failure
path where the contract permits restoration.

```actus compiles
verb fill(ins output: Buffer) -> Int {
    append(handle: ins output, byte: 0x2Au8);
    return 1;
}
```

The owner holds what the verb leaves, also when the verb gives the participant a new
value as a whole. What the participant held before ends there.

```actus compiles
verb label(ins text: String, abs count: Int) {
    text = if count == 1 { "one line" } else { "more lines" };
}

verb main() -> Int {
    erg text: String = "none";
    label(text: ins text, count: 1);
    println(string: abs text);
    return 0;
}
```

The program prints `one line`.

Only one conflicting `ins` loan may be active for a place. An `ins` loan cannot
be created from an `abs` view, stored in a longer-lived value, returned, or
passed as an owning `erg` or terminal `dat` argument.

The callee may observe the participant, `abs head = ref output;`, or a field of
it. Like an owner, it is frozen while the view lives.

Use `ins` for caller-provided buffers, in-place parser state, bounded output,
and other APIs that must mutate existing storage without replacing its owner.
