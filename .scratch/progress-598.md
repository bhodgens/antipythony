## Progress (2026-12-22, S2 wall resolved)

**S2 ADVANCES.** The mod_key mis-key root cause was confirmed and fixed on
trunk by sibling commit 03ab2db2 (gh #572/#574/#591 - same raw-deref bug,
framed as the hang face; the fix deletes the second raw payload borrow,
`mod_key = mn`). This campaign's leaf delivered:

- The RED-first regression pin: crates/ap-ce/tests/ce_598_modkey_units.rs
  (branch fix/598-cemodkey commit 75417a57; RED confirmed against the
  pre-fix binary @ 1384fb86 - row keyed mod_key="", registry dump verified;
  GREEN at tip). Merged to main as 09874d70.
- Suites on the branch: ap-ce all green except the PRE-EXISTING flake
  w2_minted_handles_never_classify_foreign (fails at baseline rev too);
  ap-cli stdlib_modules_differential 60/60.

**New stop: the shared str/Enum wall.** t3chat now dies at t3chat.py:28 ->
pydantic/types.py:1949 `class PaymentCardBrand(str, Enum)` with TypeError
decoding-str - the SAME engine bug blocking #599's fastapi ladder. Both
targets' next wall is now one leaf: the W110 synthesized-builtin-base route
must preserve native-base identity (details on #599's progress comment).
Fix leaf dispatched on branch fix/599-strenum.
