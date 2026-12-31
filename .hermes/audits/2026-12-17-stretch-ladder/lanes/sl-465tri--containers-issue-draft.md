# gh #465 leg: containers — unhashable-key SystemError leak + R1 watcher row
34|
35|## Classification
36|LIVE-BUG. Pin fresh: BYTE-EXACT vs live twin (oracle_containers.txt rc=0).
37|
38|## Divergence
39|1. One of the 7 `dict_contains(list)` rows answers
40|   `SystemError <built-in function dict_contains> returned a result with an
41|   exception set` instead of `TypeError cannot use 'list' as a dict key
42|   (unhashable type: 'list')` — an uncleared-error leak: a prior unhashable
43|   probe leaves error state so the NEXT dict_contains takes the
44|   already-set-exception arm (the gh#462 PyErr_PrintEx print-and-clear /
45|   fire_dict_watch family — error-discipline at the ce hash boundary).
46|2. `R1 [1,0,0,1]` -> `[1,0,0,0]`: rc_probe's 4th refcount row lost a hold —
47|   consistent with the same dict-view/watcher leak.
48|
49|Pin stays. Table reason -> LIVE-BUG pointer (one seam with longgc/t5small
50|error-state cascade).
51|
52|