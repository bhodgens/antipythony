1|# gh #465 leg: t5efh — antipythony arm ImportError (lost PyLong_FromString export)
2|
3|## Classification
4|LIVE-BUG / LOST-FIX (gh #462 class). Pin fresh: `t5efh_cpython314_stdout.txt`
5|(87692c68) BYTE-EXACT vs the live CPython 3.14.7 twin
6|(`.scratch/465/cpyrun/oracle_t5efh.txt`, rc=0, 15 lines).
7|
8|## Evidence
9|Antipythony arm: `import t5efh` fails —
10|`ImportError: dlopen ./libt5efh.so: symbol not found in flat namespace '_PyLong_FromString'`
11|(nm of the tip debug bin: zero `PyLong_FromString` exports).
12|The export existed at the pin commit:
13|`git grep -n PyLong_FromString 87692c68 -- crates/ap-ce/src` -> exports.rs:86-94
14|(full impl quoted below is from that commit). It is GONE at tip:
15|`git grep -c "PyLong_FromString" HEAD -- crates` -> 0. First tip-lineage
16|commit touching exports.rs without it: 8af9b9f7 (2026-11-28 unsafe-soundness
17|sweep, landed into the branch lineage later) — the function was dropped as
18|compile-drift collateral, same lost-fix class as gh #462's (A)/(B).
19|
20|## Fix (beyond one-liner file-wise but mechanical)
21|Restore the `#[no_mangle] pub unsafe extern "C" fn PyLong_FromString` body
22|from 87692c68:crates/ap-ce/src/exports.rs:86-130 into
23|crates/ap-ce/src/exports_long.rs (or exports.rs), plus the header decl in
24|include/apx_python.h. Re-run leg: pin expect exact (the twin proves the
25|oracle rows). NOT applied here: ap-ce is off-limits for this triage leaf
26|(gate baseline 185 must not churn from a triage branch).
27|
28|Pin stays. Table reason -> "lost-fix: PyLong_FromString export dropped at
29|8af9b9f7 lineage (see draft)".
30|
31|