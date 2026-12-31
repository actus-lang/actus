# Views and loans

A view and a loan change for a time how an owner may be used. `abs` observes the
value: its owner is frozen, and can be read but not changed, moved or dropped.
`ins` lends the value for one call: its owner is suspended and cannot be used at
all until the call returns.

A verb acts after its last argument is evaluated. What it observes or is lent is
still held then: `measure(bytes: abs page.text, extra: consume(bytes: dat
page.text))` is rejected (`E1016`), because `page.text` is gone when `measure`
acts. Another field of `page` may be handed over.

The owner is active again when the view or the loan ends. The compiler tracks
the origin of a returned view, and a view cannot outlive its owner.

For indexed storage, a loan refers to the selected place while the original
array or pack owner remains suspended for the call:

```actus compiles
struct Cell {
    value: u8,
}

verb update_slot(ins slot: Cell) {
    slot.value += 1u8;
}

verb update_cell(ins cells: Array[Cell, 4], abs index: u32) {
    update_slot(slot: ins cells[index]);
}
```

The exact element type and declaration must satisfy the indexed-place contract.
The compiler rejects aliasing loans, loans from read-only owners, loan escape,
and mutation while an incompatible view remains active.
