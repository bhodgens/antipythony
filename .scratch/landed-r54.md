# R54 landed - stop moved to numpy/__config__.py:86 (2026-12-24, main @ 9e382ebf)

**The numerictypes scalar band is cleared.** Landed 9e382ebf (cherry-picked
44d66ef0 from fix/t5-r53, linear, fmt-clean). Verified first-hand on the
pushed tip's fresh build:

- float band (as_integer_ratio/is_integer) fetches parent-exact
- int band (bit_count) fetches parent-exact
- numpy import now progresses ~100 lines deeper into numpy/__init__.py
- NEW NAMED STOP: numpy/__config__.py:86 -
  `"found": bool("True".lower().replace("false", ""))` -> KeyError: None.
  A str.method-chain face: chained .lower().replace() on a literal losing
  the str identity mid-chain (R55 first move: AP_IMPORT_TRACE=1 + a
  subscript-get KeyError hook to localize).

Gates on the landed tip: R53/R54 pin 11/11, numpyexec 11/0, strdtype
11/0, addtype 10/0, dtypes band 17==17, stdlib 60/60, t03 4/0, zero
signal exits, fmt-clean, numpy .so stock.

Fix mechanics: R53's arm sat in attr_get_opt's None-class_ref branch but
the tokens carry a populated class_ref by fetch time - hoisted the
scalar-method fetch above the class_ref dispatch (class_ref-agnostic).
Rename-on-seed retired with E0594 evidence.

Cleanup: fix/t5-r53 branch deleted, worktree removed, 8.7G target dir
reclaimed.

## R55 priced (next leaf)
1. Localize the KeyError: None (AP_IMPORT_TRACE=1 + subscript-get hook).
2. Fix the str.method-chain face; probe to the next stop.
3. Iterate toward NUMPY-OK; on NUMPY-OK run the full #600 chain
   (npband included) and price the comfyui/torch depth.
