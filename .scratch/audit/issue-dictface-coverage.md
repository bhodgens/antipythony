# [CONFIRMED-COVERAGE] gh #481: dict view arms added for dict_keys only - dict_items/dict_values siblings unhandled

## Origin
Adversarial audit lane sl-audit (2026-12-18), commit fbfc35fe review; matrix probe t6.py in the audit report (.hermes/audits banked copy).

## Gap
The #481 same-chain fix added block-aware arms for dict_keys (Sub/Or/iter paths); dict_items and dict_values keep the pre-fix behavior on the same operations (probe matrix rows in the audit report section on #481).

## Acceptance
- Same differential rows for dict_items/dict_values byte-exact vs CPython 3.14.7.
- Extend gh457_dictview_tuple_differential with sibling-kind rows.

## Revisit condition
Audit-fix wave (lane sl-auditfix dispatched).
