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
- REQ-CG-0011 — no test accepts and runs a conditional value in every expression position; enforced in stages 2 and 3 of bugs #145 and #146, and until then E1150 rejects the other forms (REQ-DIAG-0008, REQ-DIAG-0009, REQ-DIAG-0010).
