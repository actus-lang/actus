# Requirements Without a Test

This is the list of rules without a test that ADR-0131 section 7 describes. A
rule with an identifier that no test verifies yet is named here with the
reason, one entry per line, as the identifier, a space, an em dash, a space
and the reason. The list only shrinks: a rule leaves it in the same change
that adds its test, and the checker in `tests/traceability.rs` fails when a
rule on the list has a test. The list must be empty before Actus 1.0.

- REQ-OWN-0012 — no test shows that a failed guard rolls back its temporary access and leaves the subject unconsumed for the next pattern.
- REQ-VIEW-0014 — no test builds an `erg`, `dat` or `ins` binding from an `abs` field of a holder and expects the rejection.
- REQ-OWN-0027 — no test makes two branches disagree on the state of a moved field path and expects the rejected join.
- REQ-DIAG-0001 — no test checks that the diagnostic of an escaping reference field names the field, the source origin and the blocking scope.
- REQ-CG-0002 — no test shows that a backend refuses a representation that semantic analysis rejected as escaping.
- REQ-VIEW-0040 — no test rejects `case dat make()` or `f(x: abs make())` with `E1050` or `E1016`.
- REQ-CLEAN-0052 — no test rejects a drop contract that takes ownership of its value again.
- REQ-VIEW-0065 — no test shows that a method not declared `-> abs`, whose receiver is an `abs` binding, is not accepted as an origin-preserving view.
- REQ-VIEW-0078 — no test shows that a path component returned by `std::path` is an `abs` view whose single origin is the `abs Path` argument.
- REQ-VIEW-0079 — no test shows that the source `Path` of a native C view is not moved, dropped or mutated while the view is used; the runtime test checks only the descriptor.
- REQ-OWN-0057 — no test passes an array to a `dat` parameter and reads the caller's binding afterwards.
- REQ-OWN-0064 — no test shows that role inference depends only on the static signature, binding role, ownership state, access state and expression shape.
- REQ-OWN-0066 — no test shows that a compiler-generated scalar local cannot be returned, stored in an aggregate, borrowed beyond its call or named in source.
- REQ-VIEW-0085 — no test shows that an `abs Region[T]` cannot mutate, publish, evict or reuse the region.
- REQ-VIEW-0086 — no test shows that an `ins Region[T]` is an exclusive call-scoped loan used by the mutation and publication operations.
- REQ-VIEW-0087 — no test rejects an `abs` or `ins` region view that escapes its call, or a publication while a view is live.
- REQ-VIEW-0088 — no test shows that a mutable region loan cannot escape its call scope.
- REQ-VIEW-0089 — no test shows that an `abs` or `ins` region view prevents a remap, publication, cancellation or close while it is live.
- REQ-OWN-0075 — no test shows that the analysis never reads the history to decide anything, for example by comparing its result with a run that has no history.
- REQ-CG-0014 — cross-unit dynamic passing is not enabled yet (ADR-0017 implementation gate), so no test can pass a dynamic object across an Actus unit boundary as two ABI words.

Rules without an identifier yet: none from ADR-0029; it is superseded by ADR-0134, whose rules REQ-OWN-0079, REQ-OWN-0080 and REQ-DIAG-0013 are covered by tests.
