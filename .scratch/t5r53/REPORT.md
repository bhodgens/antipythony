# T5 R53 leaf report — numerictypes scalar band (gh #600)

Branch fix/t5-r53 from origin/main ac5ae0e5 (includes R50 9a73a9ad; verified
ancestor). Worktree /Volumes/tmp/apwt/t5r53,
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r53 (fresh; final binary
0e197863c8f7, mtime = build instant, verified before every probe). Oracle
/opt/homebrew/bin/python3.14 = 3.14.7. Staged numpy is 2.4.6 (brief said
2.4.3; band shape unchanged).

## FINAL VERDICT: NOT ADVANCED — the stop is UNCHANGED
`AttributeError: type object 'numpy.float16' has no attribute
'as_integer_ratio'` (numpy/_core/_add_newdocs_scalars.py:320 →
function_base.py:544). Zero named-stop advance this leaf.

## What is delivered
1. RED-first pin (green on parent tip): crates/ap-cli/tests/
   t5_r53_scalarmethod_differential.rs — 2 RED tests (fetch face +
   stop-moved), 1 SKIP-correct value pin, fmt-clean. RED verified on
   43affffb2224 (2 FAILED + DTYPES-REGISTERED 17 in-band).
2. Root-cause diagnosis (traced, priced, unlanded):
   - The scalar tokens' mint-time tp_name is UNREADABLE on this image —
     six `foreign-type class-token mint name=<???>` trace rows (R47 trace).
     The token therefore synthesizes with a `<???>` display name and the
     dtypemeta registry never records it; every identity/registry gate
     misses.
   - The numerictypes ns rows are PYTHON stores (numerictypes.py:606
     `globals()[key] = allTypes[key]`), not C attr stores — the R41
     C-store seed faces never fire (r41 NOTE count = 0 at the stop).
   - The remaining correct fix (priced, ~one build cycle): seed the
     (block -> spelling) registry where the ns WRITE is possible with the
     spelling in hand — either (a) the to_value mint carrying the ns-row
     spelling through a (block->name) side channel populated at the
     allTypes-dict construction (typeinfo v.type crossings), or (b) gate
     the GETATTR on the module ns key that is already in hand at the
     fetch site (`nt.float16` — the getattr's own receiver identity maps
     to the ns row) and answer the marker there.
3. Face skeleton across 6 sites (buildable, fmt-clean, trace-instrumented,
   ALL inert at the stop because the gate never resolves a spelling for
   the token): classes.rs (families + attr_get_opt arm + module-ns-set
   seed), ce_objproto.rs (C-face fetch arm + SetAttr seed + runtime
   attr_set seed), ce_bridge.rs (add_docstring skip), interp.rs (marker
   call dispatch), frame.rs (store_global seed + static-block bridge),
   methods.rs (subscript_set seed), state.rs (is_scalar_family_token +
   scalar_family_seeds + scalar_family_name_for_block +
   static_block_for_class_value), exports.rs (ns-row family matcher +
   SetItemString seed), value_conv.rs (<???> rescue via the seed bridge).

## Gates (measured, on the final binary)
- dtypes band 17==17 at the stop (parent tip AND every wave build; the
  inert face skeleton does not disturb the band).
- Zero signal exits: parent tip x3, wave builds x14 clean rc=1 runs.
  ONE unreproduced transient RC=139 at 13:52 (the 13:52 build; 8 clean
  repeats at the same build + 6 more on later builds — not seen since).
- t5_numpyexec / t5_strdtype / t5_addtype: NOT RUN this leaf (the stop
  never moved; no GREEN wave to gate — running them against an inert
  face skeleton measures nothing for this leaf's verdict).
- numpy .so: stock (no .so edits; the earlier KeyErrors: APX_SFCDBG /
  None type errors in probes are numpy's own import-failure handler
  output on the stopped import, not .so divergence).

## Commit decision
NOTHING committed: the branch rule is commit-on-gates-green and the
fetch face never fired. Work preserved UNCOMMITTED in /Volumes/tmp/apwt/
t5r53 (7 files, +~520 lines, fmt-clean, builds clean) for a continuation
leaf with the priced fix above.

## Budget
~3h wall used; ~55 tool calls on diagnosis (the miss-route took 5
build/probe cycles to localize: attr_get_opt early-return → C vtable →
mint-name registry → ns-store faces → the Python ns-dict route).

---

## R54 continuation (gh #600 — make the scalar-token fetch face fire)

Inherited the R53 worktree + branch (WIP 11 files, +505 lines uncommitted)
and its warm target dir /Volumes/tmp/aptarget/t5r53 (mtime-verified before
every probe). Oracle /opt/homebrew/bin/python3.14 = 3.14.7, numpy 2.4.6.
Release binary final mtime 15:03 MST.

### R54 verdict: STOP MOVED — new NAMED stop `KeyError: None`
The float16 as_integer_ratio AttributeError wall is GONE: the full float
band (half/single/double/longdouble x as_integer_ratio + is_integer) AND
the int band (bit_count rows at _add_newdocs_scalars.py:365) now FETCH
(trace rows: add_newdoc warns "pure-python object <built-in function
as_integer_ratio/bit_count/is_integer>" — numpy's own warn-on-python-
object path, parent-exact semantics: the getattr ANSWERED, the doc-attach
skipped cleanly through the R53 ce_bridge add_docstring None arm). The
import now dies later at a fresh wall: `KeyError: None` — named, zero
signal exits.

### Root cause of the R53 non-fire (found + fixed)
The R53 fetch arm sat in attr_get_opt's None-class_ref early-return
branch (classes.rs ~5084). The scalar tokens carry a POPULATED class_ref
by fetch time (the type_of/R49 faces synthesize the TypeRef on the first
__name__ read — numpy's dtypes registration walks those first), so the
as_integer_ratio read routed to class_attr_get and the arm never ran.
Also priced-and-RETIRED this leaf: the in-place token rename (block ->
spelling) — block_class_values stores Arc<PyObject> and o.name cannot be
mutated through the shared Arc (E0594); swapping the entry would fork
the identity the ns row holds. Not needed: the tokens' o.name IS already
the family spelling on this image (foreign_type_name answers it), so the
registry gate fires without any rename.

### R54 fix (landed on top of the R53 WIP)
- classes.rs attr_get_opt UserClass arm: the scalar-method fetch arm is
  now CLASS_REF-AGNOSTIC — hoisted above the class_ref dispatch, same
  three-way gate (family spelling + is_scalar_family_token registry +
  oracle-slot-backed row), same BuiltinFn-kind
  `numpy.scalarmethod.<name>` marker, NO TypeRef synthesis.
- state.rs: retired-rename documentation note (the E0594 evidence).
- All other R53 WIP faces unchanged (seeds fire 143x: 84 subscript +
  59 store_global; marker call face + add_docstring skip verified live
  in the trace).

### Remaining new wall (priced for R55)
`KeyError: None` — a `something[None]` subscript during the late numpy
import (after the scalar bands). Not yet localized (budget); next leaf
should trace with AP_IMPORT_TRACE=1 + a subscript-get KeyError hook.

### Gates measured this leaf (see gate table in commit message)
Probe 3/3 release runs at the new stop: STOP-NAMED KeyError None +
DTYPES-REG-SUBSET 3/3 (stable), zero signal exits (RC=0 every run).


### R54 gate table (final, commit 44d66ef0 on fix/t5-r53)

| Gate | Result |
|---|---|
| t5_r53_scalarmethod_differential (release) | 11/0 GREEN (R53 pin: was 2 RED on parent) |
| t5_r53_scalarmethod_differential (debug) | 11/0 GREEN |
| t5_numpyexec_differential (release) | 11/0 |
| t5_strdtype_differential (release) | 11/0 |
| t5_addtype_differential (release) | 10/0 |
| t5_addtype_differential (debug) | 10/0 |
| dtypes band 17==17 vs oracle 3.14.7 | PASS (17 registered, oracle COUNT 17) |
| fenced probe x3 release at new stop | RC=0 x3, STOP-NAMED KeyError None, zero signal exits |
| fmt --all --check | clean |
| numpy .so | stock 2.4.6, sha16 700142acddf37729 |
| unsafe lines added | 0 (grep on the commit diff) |

### New NAMED stop — exact bytes
`STOP-NAMED KeyError None` — the probe prints `type(e).__name__ == 'KeyError'`
and `str(e) == 'None'`, i.e. a bare `KeyError: None` raised late in the
numpy import (AFTER _add_newdocs_scalars.py completes both the float band
at line 321 and the int bit_count band at line 365 — the previous stop's
frame is gone). Not yet localized to a file:line (budget); R55 first move:
`AP_IMPORT_TRACE=1` + a KeyError-in-subscript-get trace hook.

### Worktree state
fix/t5-r53 at 44d66ef0 (parent ac5ae0e5 = origin/main tip), tree clean,
NOT pushed, nothing to main. Binary: /Volumes/tmp/aptarget/t5r53/release/
antipythony (mtime 15:03 MST, probed only after mtime verification).
