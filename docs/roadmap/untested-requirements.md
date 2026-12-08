# Requirements Without a Test

This is the list of rules without a test that ADR-0131 section 7 describes. A
rule with an identifier that no test verifies yet is named here with the
reason, one entry per line, as the identifier, a space, an em dash, a space
and the reason. The list only shrinks: a rule leaves it in the same change
that adds its test, and the checker in `tests/traceability.rs` fails when a
rule on the list has a test. The list must be empty before Actus 1.0.

- REQ-VIEW-0014 — no test builds an `erg`, `dat` or `ins` binding from an `abs` field of a holder and expects the rejection.
- REQ-DIAG-0001 — no test checks that the diagnostic of an escaping reference field names the field, the source origin and the blocking scope.
- REQ-VIEW-0079 — no test shows that the source `Path` of a native C view is not moved, dropped or mutated while the view is used; the runtime test checks only the descriptor.
- REQ-OWN-0066 — no test shows that a compiler-generated scalar local cannot be returned, stored in an aggregate, borrowed beyond its call or named in source.
- REQ-CG-0014 — cross-unit dynamic passing is not enabled yet (ADR-0017 implementation gate), so no test can pass a dynamic object across an Actus unit boundary as two ABI words.

Rules without an identifier yet: none from ADR-0029; it is superseded by ADR-0134, whose rules REQ-OWN-0079, REQ-OWN-0080 and REQ-DIAG-0013 are covered by tests.
