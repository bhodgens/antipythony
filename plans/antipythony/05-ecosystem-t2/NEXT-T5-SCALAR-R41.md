# T5 SCALAR ROUND 41 — SESSION RECORD

Date: 2026-12-14 (MST). Worktree: **fix-t5-r41** branched at 2495389b
(the R40 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned per-build
(/Volumes/tmp/aptarget/fx-t5r41). numpy .so sha256 **700142ac** stock
verified before AND after all runs (the site-packages tree untouched —
the face is entirely on OUR side of the boundary).

VERDICT: **GATE MET (wall advance) — NUMPY-OK still open**, but the
named R40 stop is DEAD, 3/3 rel+dbg clean rc=0 at a NEW NAMED,
NON-SIGNAL stop:

    TypeError: promoter must (currently) be a PyCapsule.

(the numpy._ufunc_promoter registration band — init_promoter's
PyCapsule_IsValid arm on the tuple numpy hands install_logical_ufunc_promoter;
R40's priced face (3) reached alive).

## EXECUTED — the re-mint producer NAMED, then the identity face landed

### 1. THE RE-MINT PRODUCER (named, disassembly ground truth)

The R40 doc's GetAttrString premise was INVERTED AGAIN by this round's
disassembly of the stock .so (700142ac):

- `init_string_ufuncs` (so+0x1e2614) drives `add_loops<...>::operator()`
  (so+0x1eb078 arm, `__ZN9add_loopsIJ...EEclEP7_objectP18PyArrayMethod_Spec`).
- THE FETCH: `PyUnicode_FromString("not_equal")` (so+0x1eb15c) +
  **`PyObject_GetItem(module_ns, name)`** (so+0x1eb170) — a MAPPING
  fetch on the ns dict, NOT GetAttrString. 13 GetItem sites in the
  init_string_ufuncs band (equal/not_equal/less/less_equal/greater/
  greater_equal + the string-method ufuncs).
- THE CHECK: `[result+8] == &_PyUFunc_Type (base+0x307330)` direct
  compare, else `PyType_IsSubtype` (so+0x1eb166..0x1eb174), else the
  RuntimeError "internal NumPy error: comparison not a ufunc".
  `PyUFunc_AddLoopFromSpec_int` (so+0x1c20d8) +0x28 runs the same
  compare with the PyErr_SetString "ufunc object passed is not a
  ufunc!" arm at +0x154 — the R40-named raiser.
- Live trace (APX_CE_R41_TRACE instruments, kept env-gated): the ONLY
  face numpy's fetch hits is OUR `PyObject_GetItem` (exports_pydantic)
  → `mapping_get_item` → `subscript_get` → `from_value` — whose
  plain-Opaque arm MINTED A FRESH CeObject PER CALL (ob_type = the
  kind cell, tp_name "object", minted=true). THAT is the re-mint
  producer. The R40 "GetAttrString re-mint" was the wrong seam; the
  round-trip loss is at GetItem's `r.val -> new_ref -> from_value`.
- THE STORE SIDE (named too): numpy parked the ufuncs into the module
  ns via `PyDict_SetItemString(ns, name, ufunc_block)` (trace: 134
  SetItemString rows on the _multiarray_umath ns dict incl. equal/
  not_equal/less/less_equal/greater/greater_equal, every block minted
  by numpy's `_PyObject_GC_New(&PyUFUNC_Type)` face = a REAL C-layout
  block with ob_type = the numpy static). The parked Value was the
  synthetic '<foreign object>' Str (to_value of an unminted block) —
  identity lost at the STORE, re-minted at the LOAD. Two round-trips,
  two identity losses.

### 2. THE FACE — THE MODULE-ATTR IDENTITY REGISTRY (landed)

The R16 walk-shell economy, registry-exact (the R23 foreign_dict_values
pattern, one keyspace over):

- `exports_containers::foreign_module_attr_values` — (module handle,
  attr name) -> the ORIGINAL foreign block address;
  `foreign_module_attr_note/lookup`; `foreign_module_attr_alias/
  foreign_module_alias_of` (module -> fresh ns-dict-handle alias, the
  PyModule_GetDict per-call mint problem); `foreign_module_for_ns`
  (the OWNING module handle for a dict receiver, matched by ns Arc
  address through `module_payload_any` — the R16 identity economy);
  `foreign_dict_value_lookup` (the R23 dict-registry STRING route,
  repr-quoted keys — the apostrophe quoting cost one iteration: the
  store parks under repr("equal") = `'equal'` WITH quotes).
- STORE faces park: `PyDict_SetItemString` (exports.rs — parks under
  the ns dict payload addr, the ns handle, AND the owning module
  handle), `PyModule_AddObject` (+Ref) (exports.rs), `PyObject_SetAttr`
  (exports_objproto). `PyModule_GetDict` registers the fresh ns-dict
  handle as an alias of its module (exports_numpy.rs).
- LOAD faces answer the ORIGINAL address first: `PyObject_GetItem`
  (exports_pydantic — THE add_loops fetch route: direct key, module
  alias, then the dict-registry repr-quoted route), `get_attr_impl`
  (exports_objproto — direct key + module alias). New-ref'd (a fresh
  strong ref, the GetItem contract).

### 3. RESULT — the 'not_equal' fetch now answers numpy's own block

Trace: `GETITEM o=<ns> name=equal parked=Some(<original block>)` for
all six comparison ufuncs (equal/not_equal/less/less_equal/greater/
greater_equal), then the whole string-method band, then initumath
PAST the AddLoop band to `install_logical_ufunc_promoter` →
`init_promoter` → the promoter tuple's capsule member check:
`TypeError: promoter must (currently) be a PyCapsule.`

The named TypeError "ufunc object passed is not a ufunc!" is GONE —
the fetched block keeps its numpy-static ob_type (it IS numpy's block;
no compare can fail).

## GATE RULING: MET (the wall advance; NUMPY-OK remains the charter
milestone, now one band deeper — the promoter registration).

## SUITES (release, own target dir, fresh mtime-verified binaries)

- probe release **3/3 rc=0 clean** (NUMPY-PAST-CAPSULE; trace-gated
  exec-slot error = the named promoter stop, deterministic text)
- probe debug **3/3 rc=0 clean** (identical stop, deterministic)
- numpyexec **11 passed / 0 failed**
- strdtype **11 passed / 0 failed**
- addtype **10 passed / 0 failed**
- numpy189 **10 passed / 1 failed** — the documented pre-existing
  baseline row numpy189_family_differential_byte_exact_vs_cpython,
  A/B-verified byte-identical to the R40 parent (CHECKSIG -1 +
  missing NP189-END on BOTH base and fix — residual-triage duty
  discharged: the red is NOT this leaf's).
- numpy .so sha256 **700142ac** stock verified BEFORE and AFTER.

## R42 PRICED

1. THE PROMOTER CAPSULE: `init_promoter` (so+0x1e66b8 band,
   `__ZL13init_promoterP7_objectPKcii...`) builds the promoter as
   `PyCapsule_New(NULL, "numpy._ufunc_promoter", NULL)` inside a
   `PyTuple_New(3)` + `PyTuple_Pack` (so+0x1e66c4..0x1e670c). The
   consumer `install_logical_ufunc_promoter` re-fetches it and runs
   `PyCapsule_IsValid(capsule, "numpy._ufunc_promoter")` — our
   PyCapsule_New face must answer a capsule whose NAME reads back
   exactly (the R40-priced band (3), now alive). Check
   exports_capsule.rs's name round-trip on the (NULL-pointer, named)
   ctor shape first — the face exists but this caller shape
   (name-only, no pointer, tuple-packed) was never exercised.
2. The promoter fetch itself rides the SAME module-attr registry this
   round landed (GetAttrString on the module) — verify the parked
   answer covers it (the name is "numpy._ufunc_promoter"? no — the
   promoter is parked under a module-attr by install; confirm the
   exact attr name from init_promoter's caller).
3. AFTER the promoter band: the remaining initumath tail (the
   logical ufunc registration completes → matmul/outer sorts) —
   expect the next face one band deeper, per the standing rule:
   every stop is one face deep, never the last.
