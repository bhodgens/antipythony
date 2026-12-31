1|# gh #465 leg: t5mddict — M1 managed-dict identity unstable
2|
3|## Classification
4|LIVE-BUG. Pin fresh vs live twin (oracle_t5mddict.txt byte-exact vs
5|expected/t5mddict_cpython314_stdout.txt; note the twin itself exits rc=139
6|AFTER printing all 18 rows — the documented 3.14.7 teardown fragility
7|already recorded in the driver comments; the stdout capture is the pin).
8|
9|## Divergence (single row, whole leg)
10|```
11|-M1 dict_nonnull=1 stable=1
12|+M1 dict_nonnull=1 stable=0
13|```
14|`PyObject_GenericGetDict(inst)` twice on the same instance answers two
15|distinct handles on antipythony (the managed dict re-mints instead of
16|returning the cached __dict__). Rides the same ce dict-face as the
17|longgc/containers/t5small corruption cluster and the capsule refcount row.
18|
19|Seam for the fixer: ap-ce PyObject_GenericGetDict cache arm (the managed
20|storage path); gh #468 dd62aac6 touched the generic get/set dict face
21|(attr_set_protocol MRO-first rework) — suspect window for the identity
22|drift (regression-window blame: pins 2026-11-29, all campaign commits
23|2026-12-01..17 are the blame surface; #468 is the most recent dict-path
24|touch).
25|
26|Pin stays. Table reason -> LIVE-BUG pointer.
27|
28|