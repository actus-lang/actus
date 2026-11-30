# Requirements Without a Test

This is the list of rules without a test that ADR-0131 section 7 describes. A
rule with an identifier that no test verifies yet is named here with the
reason, one entry per line, as the identifier, a space, an em dash, a space
and the reason. The list only shrinks: a rule leaves it in the same change
that adds its test, and the checker in `tests/traceability.rs` fails when a
rule on the list has a test. The list must be empty before Actus 1.0.

- REQ-OWN-0012 — no test shows that a failed guard rolls back its temporary access and leaves the subject unconsumed for the next pattern.
- REQ-CLEAN-0010 — no test shows that a destructor is not inferred from a field name, such as a struct with a `close` or `drop` field that gets no cleanup.
- REQ-CLEAN-0016 — no test shows that cleanup needs no background task, collector thread or run-time drop record, for example by checking that the generated code allocates nothing for cleanup.
- REQ-CLEAN-0020 — no native test under a memory checker builds a holder of an `abs` field and shows that the viewed value is released only by its owner.
- REQ-VIEW-0014 — no test builds an `erg`, `dat` or `ins` binding from an `abs` field of a holder and expects the rejection.
- REQ-OWN-0027 — no test makes two branches disagree on the state of a moved field path and expects the rejected join.
- REQ-DIAG-0001 — no test checks that the diagnostic of an escaping reference field names the field, the source origin and the blocking scope.
- REQ-CG-0002 — no test shows that a backend refuses a representation that semantic analysis rejected as escaping.
- REQ-CLEAN-0024 — no test or check shows that code generation emits no drop flag or other hidden run-time ownership state, for example by inspecting the generated code of a conditional move.
- REQ-VIEW-0040 — no test rejects `case dat make()` or `f(x: abs make())` with `E1050` or `E1016`.
- REQ-CLEAN-0045 — no test shows that the value of a nested `?` lives in its generated local until the end of the scope.
- REQ-CG-0008 — no test reaches the expression lowering with a `?` to show the internal error.
- REQ-CLEAN-0052 — no test rejects a drop contract that takes ownership of its value again.
- REQ-CLEAN-0053 — no test shows that a scalar is never released and that a scalar moved in the right operand of `&&` or `||` needs no join.
- REQ-CLEAN-0033 — no native test gives the elements of an array distinct drop output, so the release order (last element first) is not checked.
- REQ-VIEW-0065 — no test shows that a method not declared `-> abs`, whose receiver is an `abs` binding, is not accepted as an origin-preserving view.
- REQ-CLEAN-0064 — no test derives a view from a view in the caller and shows that the cleanup plan ends it without a second owned drop.
- REQ-VIEW-0078 — no test shows that a path component returned by `std::path` is an `abs` view whose single origin is the `abs Path` argument.
- REQ-VIEW-0079 — no test shows that the source `Path` of a native C view is not moved, dropped or mutated while the view is used; the runtime test checks only the descriptor.
- REQ-OWN-0057 — no test passes an array to a `dat` parameter and reads the caller's binding afterwards.
- REQ-OWN-0064 — no test shows that role inference depends only on the static signature, binding role, ownership state, access state and expression shape.
- REQ-OWN-0066 — no test shows that a compiler-generated scalar local cannot be returned, stored in an aggregate, borrowed beyond its call or named in source.
- REQ-CLEAN-0071 — no test builds a `for` loop whose body owns a resource and leaves it by `break`, `continue` or `return` to show the loop cleanup plan runs.
- REQ-CLEAN-0072 — no test shows that a generated scalar local is released at the end of its call scope.
- REQ-VIEW-0085 — no test shows that an `abs Region[T]` cannot mutate, publish, evict or reuse the region.
- REQ-VIEW-0086 — no test shows that an `ins Region[T]` is an exclusive call-scoped loan used by the mutation and publication operations.
- REQ-VIEW-0087 — no test rejects an `abs` or `ins` region view that escapes its call, or a publication while a view is live.
- REQ-VIEW-0088 — no test shows that a mutable region loan cannot escape its call scope.
- REQ-VIEW-0089 — no test shows that an `abs` or `ins` region view prevents a remap, publication, cancellation or close while it is live.
- REQ-CLEAN-0078 — no test shows that a `zero_on_drop` value is zeroed only when its owner is cleaned up and that borrowing it never clears it.
- REQ-CLEAN-0080 — no test shows that the zeroing of a `zero_on_drop` owner runs after the cleanup of its nested fields.
- REQ-OWN-0074 — no test shows that a loop body is analyzed once and records a `joined` event after the loop and none at the start of an iteration.
- REQ-OWN-0075 — no test shows that the analysis never reads the history to decide anything, for example by comparing its result with a run that has no history.
- REQ-CLEAN-0079 — the native test covers the scope exit of a `zero_on_drop` owner only, not explicit drop, early return, loop exits or transfer paths.
- REQ-CG-0014 — cross-unit dynamic passing is not enabled yet (ADR-0017 implementation gate), so no test can pass a dynamic object across an Actus unit boundary as two ABI words.
- REQ-PARSE-0004 — lands with the rename to `Expr::DottedCall` (ADR-0136 step 2).
- REQ-TYPE-0015 — lands with `Expr::Constructor` and the resolution (ADR-0136 step 1).
- REQ-TYPE-0016 — lands when the analyzer loses the method-call path (ADR-0136 step 2).
- REQ-CG-0015 — lands with `Expr::Constructor` (ADR-0136 step 1) and the removal of the method-call path (step 2).

Rules without an identifier yet: none from ADR-0029; it is superseded by ADR-0134, whose rules REQ-OWN-0079, REQ-OWN-0080 and REQ-DIAG-0013 are covered by tests.
