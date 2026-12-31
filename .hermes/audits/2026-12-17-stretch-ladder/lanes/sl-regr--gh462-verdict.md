# gh #462 fix verdict (leaf sl-regr, branch sl/regr-462 @ af1e972d)

ALL THREE regressions fixed + wired into CI. The weakdict differential is
byte-exact vs the committed pin (all 19 lines); the g10_tp_new antipythony
pin is byte-exact; #453's cached-instance identity row closes with it.

## Fix A — PyErr_PrintEx print-and-clear (rows 1-2) — RESTORED, ONE DEVIATION
9ab9673c's err_take+print body restored at crates/ap-ce/src/exports_pydantic.rs
(the swallow body from f056ccb8 was the regression).

DEVIATION FROM THE DRAFT: the verbatim 9ab9673c body printed to STDOUT.
The gh #462 blast-radius sweep (29 ce-s1 legs vs their pins) proved that
breaks the buffer + capsule differentials: those extensions call
PyErr_Print() on set-and-forget errors whose stdout pins were captured
SEPARATELY, and CPython's PyErr_Print writes to sys.stderr — the 9ab9673c
posture was itself a divergence that only survived because the weakdict
driver merges streams. The committed weakdict pin is a 2>&1 capture where
the error lines land FIRST either way (the runtime holds Python print()
output until the run-end flush), so the restored body uses eprintln!
(STDERR): weakdict pin stays byte-exact AND buffer/capsule stdout pins
stay byte-exact. Verified: buffer stdout EXACT, capsule stdout-stream
byte-identical to the base binary, weakdict merged EXACT.
PyErr_Print (exports_t5r4.rs:310) reviewed: body is UNCHANGED from
fa6093c7 (never regressed) and unreachable for extensions — the apx header
#define's PyErr_Print() to PyErr_PrintEx(1). Left alone.

## Fix B — pydict.clear CLEARED fire (rows 4-5) — RESTORED VERBATIM
crates/ap-run/src/builtins_modules.rs ~:38035 ("pydict","clear"):
`crate::weakrefs::fire_dict_watch(&Value::Dict(d.clone()), None, None, 4);`
before `return Ok(Value::None);` — mirrors the intact methods.rs:3501 twin.
D2 `0,1,2,4` + D3 `before=4` rows green.

## Fix C — token type-name + g10 identity: the draft's hypothesis was WRONG
state.rs:3443 was NOT the cause (that arm only answers for ce-MINTED
handles; the tokens are runtime Opaque values). Two real roots, both
probed first-hand (APX_G10DBG instrumentation, since removed):

1. W4/weakdict: the fa6093c7 "four sites" weakref-token type arms were
   DROPPED wholesale in the t5-band merge churn (ReferenceType count:
   builtins.rs 10->3, classes.rs 7->0, interp.rs 11->0; the builtins
   `_weakref_token|_weakref_proxy` intern/type/fallthrough arms, the
   classes.rs ref-Display + __class__ arms, six interp.rs arms
   (call_value type-route, isinstance tn resolver, class_protocol_builtin
   x2, attr_get __class__, __class__ tname match), the builtins install
   "ref"/"PyCapsule" type names, and the builtins_modules native_attr
   __class__ arm). Restored all 11 sites verbatim in shape (tagged
   gh #462 restore). Python-side weakref.ref(t) type name ALSO fixed —
   the triage note "even the Python-side answers object" was the same
   lost arms, one root.

2. g10 B identity: gh #93 (d9b2a560) made PyType_FromSpec register a real
   heaptype BLOCK, so C-side PyType_GenericAlloc(cls) took the layout
   branch and returned a RAW instance block whose ob_type = the type-block
   address — kind_of_word sees kind=None, the ce_bridge G10 adoption arm
   (which requires a minted CeInstance payload) never fires, a fresh
   instance is allocated: identity lost + type answers "object". Fix at
   the alloc face: crates/ap-ce/src/exports_pydantic.rs PyType_GenericAlloc
   — for a spec-registered block (spec_of_heaptype_block hit) whose spec
   has basicsize==0 and nitems==0, mint the pre-gh93 CeInstance handle
   shape (payload_alloc + new_ce_instance) so the bridge adopts it.
   Foreign/numpy/pybind layout paths (nonzero basicsize, foreign probe,
   non-FromSpec types) are untouched — that is what the np/torch legs pin.

## Gates (all first-hand, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-regr,
`env -u PYTHONUNBUFFERED` — the harness shell exports PYTHONUNBUFFERED=1,
which reorders MERGED-stream captures vs the pins):
- weakdict differential: BYTE-EXACT vs pin, 6/6 runs stable.
- g10_tp_new: BYTE-EXACT vs antipythony pin (both rows).
- ap-ce release battery: 185 passed / 0 failed / 2 ignored = baseline.
- ap-run lib: 37 / 0.
- ap-cli stdlib: 60 / 0.
- build_ext_gate: 17 / 0 (16 baseline + the NEW weakdict leg).
- t5_npband: 10 / 0 (--test-threads=1; see flake note).
- t5_numpy189: 11 / 0. t5_numpyexec: 11 / 0.
- rustfmt: clean on all touched files (the ONE interp.rs:17522 fmt diff is
  pre-existing on the committed tree, untouched by this leaf).
- unsafe: zero new unsafe lines (gate stock unchanged).

## CI wiring (the draft's "gate to wire after fixes")
- crates/ap-cli/tests/build_ext_gate.rs::
  build_ext_weakdict_tier_byte_exact_vs_cpython — dual-compiles
  tests/ce-s1/weakdict.c (both arms), asserts per-stream rc/stdout/stderr
  equality antipythony-vs-CPython 3.14 AND the merged (stderr++stdout)
  stream vs the committed 19-line pin. All three #462 regression classes
  now mechanically gated.
- tests/ce-examples/g10new.c + g10new_probe.py: cached-instance identity
  arm (variant B — tp_new returns a PyType_GenericAlloc singleton) added
  to the LIVE dual differential; the existing CI test covers it
  automatically. This closes #453 DoD item 3 (the CI blind spot the triage
  leaf flagged).
- Sweep harness kept at .scratch/gh462-ce-s1-sweep.sh.

## Pre-existing residuals observed (NOT introduced here; unchanged mine==base)
containers (dict_contains SystemError + R1 row), g6_dynexc (roundtrip cls),
t5mddict (stable=0), t5small, g1_vectorcall/t5efh rc=1 legs, longgc +
t5r4w3 SIGSEGV, t5r4w2 HANG (>240s) — all byte-identical on the
sl-slicesc base binary. NOTE: npband legs FLAKILY fence-timeout or
rc=-1-skip when OTHER cargo lanes hold the heavy gate under load;
--test-threads=1 alone still flaked once; the suite runs 10/0 in 3.7-5s
when the machine is quiet (verified twice on the final tree).

## #453 cross-ref
Symptom rows 1-2 of this leaf ARE #453's g10 rows; behavior fixed. #453
can close on this landing (its DoD 1: g10 arm byte-exact VERIFIED; DoD 2:
token + FromSpec type names VERIFIED; DoD 3: g10new.c extended + gate
green VERIFIED).

## Definition of done (from the draft)
"antipythony arm byte-exact vs the committed pin (all 19 lines)" — DONE.
"ap-ce release battery >= baseline" — DONE (185/0 = baseline).
"stdlib 60/0" — DONE.
