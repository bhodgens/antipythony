# gh #465 leg: pydantic_diff — ce-face rows (type names, writer, X-band)
29|
30|## Classification
31|LIVE-BUG composite; the "#445/#467-era stale pin" hypothesis is DISPROVEN:
32|the committed cpython314 pin is BYTE-EXACT against a fresh live CPython
33|3.14.7 twin compile (.scratch/465/cpyrun/oracle_pydantic_diff.txt), so the
34|pin is a valid oracle today. Divergences are all on the antipythony arm.
35|
36|## Divergence families (25 rows differ)
37|1. TYPE-NAME family (T1-0..T1-14, T9/T10): `(PyObject*)tp->tp_name`-shaped
38|   reads answer "object" where the oracle answers int/bool/list/... —
39|   IDENTICAL ROOT to capsule P8 ('object' object has no attribute) and
40|   t5small none-is-macro=0: the ce face lost native-type-name resolution.
41|2. GENERIC-DICT family (M11 `<null>` -> `{}`): GenericGetDict on a dict-less
42|   instance materializes {} where CPython returns NULL (no dict created) —
43|   same seam as t5mddict M1 stable=0 (re-mint vs cache; here vs lazy-null).
44|3. UNICODE face (U5 writer-fill posture: '{7}' vs '\x00\x00\xx00'; U7
45|   AsEncodedString answers str 'café' not bytes b'caf\xc3\xa9' — the
46|   encoded-arms returns the wrong type at the ce face).
47|4. Error/iter rows (C3, I1, I3, E1, E4, X3, X5, X7, X8, X9): the X8
48|   `[('k', 1)]` -> `<null>` (item iteration NULL) follows from the
49|   uncleared-error leak seen in containers (one SystemError-class leak
50|   poisons the next probe row).
51|
52|## Fix pricing
53|One seam each for (1) ce type-name face, (2) managed-dict lazy-null+cache,
54|(3) unicode writer/encode faces; (4) is expected to collapse when the
55|error-discipline fix (containers/longgc draft) lands. Suggested split:
56|two follow-up issues (type-name+capsule cluster; dict/error cluster),
57|not one mega-fix.
58|
59|Pin stays. Table reason -> LIVE-BUG pointer.
60|