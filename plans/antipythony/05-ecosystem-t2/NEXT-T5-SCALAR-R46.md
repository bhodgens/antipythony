# T5 SCALAR ROUND 46 — SESSION RECORD

Date: 2026-12-15 (MST). Worktree: **fix-t5-r46** branched at c43c6c33
(the R45 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned per-build
(/Volumes/tmp/aptarget/fx-t5r46). numpy 2.4.3 stock — every face is on
OUR side of the boundary (site-packages untouched). NOTE: the numpy .so
sha256 today is **d9c3921b**, not the R45 doc's 700142ac — the venv
numpy differs from the R45-era image (not touched by this round; all
A/B comparisons this session ran the SAME current .so on both binaries,
so wall-relative conclusions hold).

VERDICT: **WALL ADVANCED — THE __reduce__ FACE LANDED, NEXT STOP NAMED.**
The R45 stop (`AttributeError 'object' object has no attribute 'reduce'`)
is DEAD; the probe now dies 3/3 release AND 3/3 debug rc=0 clean at a NEW
named non-signal stop:

    AttributeError 'type' object has no attribute 'base'

Suites at baseline (numpyexec 11/0, strdtype 11/0, addtype 10/0).
NUMPY-PAST-CAPSULE True throughout. No signal exit anywhere in the gate.

## THE PRODUCER (named live — the twice-validated rule)

APX_CE_TRACE at the stop: `[t5on] ATTR-MISS kind=Opaque obj_name=
'<apx.instance of numpy.ufunc at 0x…>' attr=reduce`. numpy's ufunc
singletons (add/multiply/sin/…) cross to Python as Opaque instance
tokens; CPython answers their methods/getsets through PyUFunc_Type's
tp_methods/tp_getset — we served NOTHING on them, so the first
`um.maximum.reduce` fetch (numpy/_core/_methods.py:18, imported at
numpy/_core/__init__:128) AttributeError'd with the Opaque type_name
'object' (the R45 doc's "pickle __reduce__ band" premise: the fetch is
the ufunc `.reduce` method, not pickle's `__reduce__` — same surface
family, different producer).

En-route producer chain mapped (all live-traced):
- `type(sin)` (numpy/_core/numeric.py:66, `ufunc = type(sin)`) is the
  ONLY route the ufunc CLASS enters Python land; dispatches through
  class_protocol_builtin's "type" arm (interp.rs:15601) — NOT
  builtin_type (pin-verified: builtin_type sees ZERO 1-arg calls all
  run).
- `getattr(new, attr)` in function_base.add_newdoc (:544) fetches the
  ufunc member surface off that class for the whole _add_newdocs band.

## THE FACES (what landed)

1. **THE UFUNC INSTANCE FACE** (interp.rs attr_get Opaque arm): tokens
   `<apx.instance of numpy.ufunc at 0x…>` answer the PyUFunc_Type
   surface — methods reduce/accumulate/reduceat/outer/at/resolve_dtypes/
   _resolve_dtypes_and_context/_get_strided_loop as module-dotted
   BuiltinFn markers (the ce_objproto class-token mint shape), getsets
   identity/nargs/nin/nout/ntypes/types/signature as CPython-plausible
   values (probed 3.14.7 np.add: nargs=3, nin=2, nout=1, identity=0).
   Attrs-first: multiarray.py's _override___module__ writes
   __module__/__qualname__ through the Opaque setattr face before this
   arm sees a read — parked values win (the gh #94 contract).

2. **THE CELL-NAME FACE** (value_conv heaptype-instance arm): our own
   PyUFunc_Type layout cell (the gh #182 two-level bind) carries no real
   tp_name — instance tokens were minted `<apx.instance of object at…>`;
   now name_for_cell(PyUFunc_Type) maps to "numpy.ufunc".

3. **THE INTERPED UFUNC CLASS FACE** (class_attr_get): the interned
   numpy.ufunc type (bare __name__ 'ufunc', repr `<class
   'numpy.ufunc'>`) answers the same member family as getset-style
   markers. MARKER-KIND LESSON (3/3 SIGSEGV live A/B): the marker kind
   must be BuiltinFn — a Descriptor-kind marker crossing into numpy's C
   add_docstring (Py_TYPE dispatch on the receiver) crashed 3/3; the
   BuiltinFn-marker receivers pass.

4. **THE IMPOSTOR-OBJECT FACE** (class_attr_get): the ns 'ufunc' entry
   in numpy._core can be a class value whose class_ref TypeRef is named
   "object" without being the interned builtins object class (a
   type(sin) product captured on an earlier-generation token). The
   member family is served on it, keyed by pointer-identity exclusion of
   the REAL interned object class (named via the interned_type(object)
   backtrace pin — the decisive provenance instrument this round).

## THE REGRESSION FIGHT (the round's main lesson)

The first fix wave (ufunc instance face + a FOREIGN-CLASS getset face +
a class_ref population in attr_get_opt) advanced the probe through FOUR
more named stops (base → coords → scalar_input → __ge__) but regressed
the numpy.dtypes C registration band: strdtype/addtype's retry-import
pin counted **25 → 2** registered DType wraps (the band the addtype
leaf landed). Bisect (env-gated kill switches, kept in the commit):
NOT the impostor face, NOT the getset family, NOT the ufunc-instance
face, NOT the cell rename, NOT the cpb type arm — the delta that
mattered was the class-protocol ANSWERING on foreign-type class tokens
(the attr_get_opt class_ref population): where the parent build raises
AttributeError (numpy's add_newdoc/_add_docstring wraps its body in
try/except — swallowed, parent-proven safe), the populated class
protocol answered __base__-family names and derailed numpy's C-side
dtypes registration. Worse: killing the population alone SIGSEGV'd with
the other faces live.

FINAL SHAPE (what is committed): parent-exact behavior for foreign-type
class tokens (early Ok(None) — their misses stay AttributeError, the
base/coords/scalar_input/__ge__/BoolDType walls PRICED to R47), plus
faces 1-4 above. strdtype/addtype back to baseline (25/25 retry
registrations re-verified by hand on both binaries).

## WALL LEDGER THIS ROUND

AttributeError 'object' object has no attribute 'reduce' (R45 stop)
  -> ufunc instance face answers .reduce etc.
  -> AttributeError 'type' object has no attribute 'base'
     (CURRENT stop — the flatiter/generic class getset band;
     add_newdoc('numpy._core','flatiter',('base',…)). The foreign-class
     faces that fix it are DIAGNOSED but parked: they advance the probe
     through base→coords→scalar_input→__ge__→BoolDType but carry the
     dtypes-band regression priced above. R47 must land them WITH the
     registration-band fix — the correct shape is likely the foreign
     class tokens answering getsets only when numpy's C band has
     completed, or serving the descriptors via the tp_methods/
     tp_getset image walk (the R42 pattern) instead of name tables.)

## R47 PRICED (the new wall)

- The foreign-class getset face done registration-safe: serve the
  numpy class getsets from the image (tp_getset walk, the R42
  tp_methods pattern) or scope the face to post-C-band execution.
- The dtypes-band derailment mechanism named precisely (which C probe
  consumed the wrong answer) — the bisect narrowed it to the foreign
  class-protocol answering; one APX_CE_TRACE run on the C band with
  R41 TRACE names the exact consumer.
- The 'identity'-on-impostor wall is COVERED by face 4 (probe advanced
  past it in the intermediate builds; reverted only with the foreign
  faces).

## GATE

- probe release **3/3 rc=0 clean** (NUMPY-FAIL AttributeError 'type'
  object has no attribute 'base'; NUMPY-PAST-CAPSULE True; fresh
  release binary mtime 14:22)
- probe debug **3/3 rc=0 clean** (same stop, same text; fresh debug
  binary mtime 14:38 — the R44-paid debug debt stays paid)
- numpyexec **11 passed / 0 failed** (baseline)
- strdtype **11 passed / 0 failed** (baseline; the mid-round 10/1
  regression FIXED — 25/25 retry registrations re-verified by hand
  against the parent-tip binary)
- addtype **10 passed / 0 failed** (baseline; same mid-round regression
  FIXED)
- numpy 2.4.3 stock (see the sha note above)
- no zombie probes on the host during gates (swept)
- signal-exit rule: zero SIGSEGV/SIGBUS in the final gate (the
  mid-round SIGSEGV/SIGBUS variants were bisected away — none in the
  committed shape)
