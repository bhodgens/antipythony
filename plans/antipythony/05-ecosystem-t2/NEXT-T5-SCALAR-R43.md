# T5 SCALAR ROUND 43 — SESSION RECORD

Date: 2026-12-14 (MST). Worktree: **fix-t5-r43** branched at a9e0dc36
(the R42 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned per-build
(/Volumes/tmp/aptarget/fx-t5r43). numpy .so sha256 **700142ac** stock
verified before AND after all runs (the site-packages tree untouched —
every face is on OUR side of the boundary).

VERDICT: **WALL ADVANCED TWO NAMED STOPS, NEXT STOP NAMED — NUMPY-OK
still open.** The R42 stop ('str' object has no attribute 'type') is
DEAD; the probe now dies at a NEW named non-signal stop:

    AttributeError: 'numpy.dtype' object has no attribute 'kind'

3/3 rel clean rc=0, deterministic text, no signal exit. Suites at
baseline (numpyexec 11/0, strdtype 11/0, addtype 10/0).

## THE PRODUCER (named, this round — the R42 pricing asked for exactly this)

APX_CE_TRACE to_value UNMINTED-BT: the descr instances crossing
to_value during the exec band come from
`module_from_cpython_def → to_value_impl` — the exec band's OWN descr
products (the BoolDType..ULongLongDType cluster created inside
numpy's Py_mod_exec by _add_dtype_helper et al). Their ob_type IS
numpy's real dtypemeta statics (tp_name="numpy.dtypes.BoolDType" etc;
trace words: w0=0x50000c0000000 immortal tag, w1=the dtypemeta, w2/w3
= live descr fields). NOT walk-band statics — a NEW descr population
one round-trip deeper than R16's economy.

## THE FACE (landed)

1. **The descr-instance identity token** (state.rs + value_conv.rs,
   the block_class_values pattern one keyspace over):
   - `is_descr_instance_block(h)`: an unminted block whose ob_type IS
     a recorded dtypemeta class block.
   - to_value: ONE identity-cached Opaque token per descr address
     (`numpy.descr_instance_{:#x}`) — kills the per-call '<foreign
     object at X>' Str re-mint (the R42 stop's exact producer).
   - from_value: the token answers the ORIGINAL block address
     (address parsed out of the token text — the gh #95 pattern-side
     rule: never enrich the token, key the face on its text).
2. **The descr-token attr face** (interp.rs attr_get): .fields/
   .subdtype/.names -> None, .type -> to_value(typeobj@0x10), .kind/
   .byteorder -> the chars @0x18/@0x1a, .itemsize/.alignment ->
   @0x38/@0x3c, .isnative -> the byteorder char, .isbuiltin -> 1,
   .shape/() -> empty, .ndim -> 0. Serves BOTH the descr-instance
   tokens AND the R18 walk-shell descr tokens (numpy.walk_descr_<x>).
   PLAUSIBILITY GATE (the signal-exit lesson, hit twice this round):
   the block's ob_type must resolve a readable tp_name through the
   shim's fault-free probe before ANY C-field walk; walk-shell descrs
   bypass it (their ob_type IS walk_meta whose +0x18 is 0 BY DESIGN —
   the R17 ground truth). A datetime64 mis-hit handed back a
   name-tail-ASCII "singleton" (0x72616c6163732072) and SEGV'd 3/3 —
   gated now (align+range+typeobj probe), clean rc=0 5/5 after.
3. **The dtype() ctor face** (classes.rs instantiate, the
   foreign-class-token arm): `dtype(<scalar class>)` lands here; the
   scalar's singleton descr block (+0x3A8 tail) parks on the instance
   as attrs["__ap_descr_block__"] (registry + case-insensitive
   family-sweep resolution + plausibility gates), with a LAZY arm on
   the attr face reading it from attrs["__value__"] when the
   ctor-time registry lookup missed (the str_ family: scalar
   metaclasses not yet classified at _type_aliases time).

## WALL LEDGER THIS ROUND (the descent, honest)

'str' has no .type (R42 stop)
  -> 'object' has no .type          (descr tokens landed; walk-shell
                                     descrs still unanswered)
  -> 'numpy.dtype' has no .itemsize (dtype() ctor face landed)
  -> 'numpy.dtype' has no .kind     (CURRENT stop — see R44 pricing)

## R44 PRICED (the new wall)

The UserInstance("numpy.dtype") descr products reach `_scalar_type_key`
(dtype(typ).kind, numerictypes.py:597) with the attr face NOT firing:
the APX_CE_TRACE at the final stop shows **zero** dtype-ctor-arm hits —
the kind-reading dtype() call resolves through a DIFFERENT producer (not
the foreign-class-token arm; likely the ce_bridge dtypemeta class-call
face or a Type-interned instantiate path that bypasses both my arm AND
alloc_instance's numpy.dtype gate). Price first (the twice-validated
rule): trace the exact producer of the kind-reading dtype instance
(APX_CE_TRACE + a temporary trace ON alloc_instance keyed
t.name=="numpy.dtype"), THEN either (a) extend that producer to park
__ap_descr_block__, or (b) move the lazy __value__ resolution earlier so
it catches the str_/datetime64 spellings (the sweep aliases Str/String
are already handled; datetime64 mis-hits are already gated). The
remaining numpy/__init__ tail (matmul/outer sorts, lib import chain)
stays one face deep, never the last.

## GATE

- probe release **3/3 rc=0 clean** (NUMPY-FAIL AttributeError
  'numpy.dtype' object has no attribute 'kind'; NUMPY-PAST-CAPSULE
  True) — deterministic text, no signal exit
- numpyexec **11 passed / 0 failed** (baseline)
- strdtype **11 passed / 0 failed** (baseline)
- addtype **10 passed / 0 failed** (baseline)
- numpy .so sha256 **700142ac** stock before AND after
- no zombie probes on the host during gates (swept)
- debug binary NOT gated this round (time-boxed); the signal-exit
  hazards found en route (datetime64 garbage singleton) are gated by
  construction — the successor leaf must re-run rel+dbg 3/3 before
  any merge ruling.
