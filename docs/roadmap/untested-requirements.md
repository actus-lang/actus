# Requirements Without a Test

This is the list of rules without a test that ADR-0131 section 7 describes. A
rule with an identifier that no test verifies yet is named here with the
reason, one entry per line, as the identifier, a space, an em dash, a space
and the reason. The list only shrinks: a rule leaves it in the same change
that adds its test, and the checker in `tests/traceability.rs` fails when a
rule on the list has a test. The list must be empty before Actus 1.0.

- REQ-DIAG-0001 — no test checks that the diagnostic of an escaping reference field names the field, the source origin and the blocking scope.
- REQ-CG-0014 — gated by the implementation gate of ADR-0017: cross-unit dynamic linking is disabled, so no program can pass a dynamic object across an Actus unit boundary; the rule becomes testable when the gate opens.

Rules without an identifier yet: none from ADR-0029; it is superseded by ADR-0134, whose rules REQ-OWN-0079, REQ-OWN-0080 and REQ-DIAG-0013 are covered by tests.
