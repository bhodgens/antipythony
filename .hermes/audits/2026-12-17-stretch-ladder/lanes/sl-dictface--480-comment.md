# gh #480 fix — t5small leg: token identity rows + objcore SystemError cascade

**Verdict: FIXED — leg byte-exact vs pin, removed from `known_red_reason`,
now enforcing.**

Three distinct seams, one leg (each RED-pinned against
expected/t5small_cpython314_stdout.txt, oracle-fresh per triage):

## 1. `tokens stable=0 none-is-macro=0` — the probe-side ABI drift
T5-RELSGV (post-pin) moved the exported `_Py_NoneStruct/_Py_TrueStruct/
_Py_FalseStruct` from **pointer cells** to **inline singleton structs**
(crates/ap-ce/src/state.rs — "the symbol address IS the object", the
pybind identity contract). exports_t5small's `alias_data!` band dropped
the three cells accordingly, but `tests/ce-s1/t5small_cpython_compat.h`
still declared `extern apx_PyObject *_Py_NoneStruct;` — under the flat
dlopen namespace that bound to the inline struct, so the antipythony-arm
`_Py_NoneStruct == Py_None` compare read the struct's **word 0 (the
refcnt isize::MAX)** as a pointer. stable/none-is-macro were computing
against garbage, not a runtime identity bug. (The other cells —
_NotImplementedStruct/_EllipsisObject/_PyWeakref_* — remain real
AtomicUsize cells; `nonnull=1` held, matching the pin's split.)
**Fix (test-side, the CPython-ABI-correct spelling):** the compat header
declares the three as `extern char _Sym[1]` on the antipythony arm (bare
symbol name = object address) and the .c uses one `APX_NONE_OBJ`-style
spelling per arm. Runtime exports unchanged — they already carry the
exact contract (verified live: `apx_Py_None() == &_Py_NoneStruct`).

## 2. `probe_objcore` SystemError `_PyType_Lookup: object has no type dict`
The probe mints a bare object (`_PyObject_New(NULL)` → payload = bare
Namespace "object") and looks up through it. Two gaps:
- `class_type_ref_of` answers None for the bare Namespace → the
  documented SystemError arm fired; CPython's arm passes
  `&PyBaseObject_Type`, whose dict HAS `__init__`.
  **Fix:** exports_t5small routes the bare-"object" payload to a NEW
  PRIVATE object-root TypeRef (`slots::object_root_type_ref`) seeded with
  the `__init__` marker (CPython's object dict carries the slot wrapper).
  A/B-PROVEN scoping: seeding the SHARED FromSpec `object_root_ref`
  instead leaked the marker into ap-run's class machinery and broke the
  bufferslot/nd legs (`NameError: name 'object.__init__' is not defined`)
  — the private root keeps the lookup face without touching any MRO.
- `getdict-null`: `_PyObject_GetDictPtr` returned the attrs-store holder
  for the bare object; CPython's `object` instances are dict-LESS (NULL).
  The pin row is the oracle; the old ce_t5small_units assertion
  (`assert!(!dp.is_null())`) pinned OUR divergence, not ground truth.
  **Corpus honest-fix:** face now answers NULL for the bare Namespace
  "object" payload only (every other object keeps the attrs route), and
  the unit assertion is corrected to the CPython contract with the triage
  citation. Non-object Namespaces (SimpleNamespace) unaffected.

## 3. `lookup direct/mro: found` — the pin-era crash-masked class round-trip
The C probe hands a Python-defined class (`Base`) to `_PyType_Lookup`. The
class Value round-trips through `from_value`'s no-spec UserClass arm →
`mint_type_token_block_no_spec`, whose co-allocated CeObject payload IS the
real runtime class Arc — but `to_value`'s heaptype arm never read it back:
it synthesized a fresh **class_ref-less** UserClass, so
`class_type_ref_of` answered None → SystemError. (A/B-checked against
#455: at 8ec8d531 the park was NOT exception-scoped for this shape —
`block_class_values` was only ever populated for foreign blocks; the
pin-era rows were simply masked by the earlier objcore crash and this leg
never reached them on the antipythony arm. So this is NOT a #455
regression; the #455 err-state interaction CHECK for this leg is the
objcore SystemError's cause-carriage, which behaved as documented — see
the #472 note.)
**Fix:** value_conv's heaptype arm reads back the mint's OWN
`CePayload::Opaque` when the block is one of our registered type tokens
(`is_type_token`), restoring the identity economy for OUR tokens;
#455's exception-only `block_class_values` park and the foreign-block
synthesis both stay byte-for-byte intact.

## Files
- tests/ce-s1/t5small_cpython_compat.h + tests/ce-s1/t5small.c (row 1)
- crates/ap-ce/src/slots.rs (private lookup root), exports_t5small.rs
  (_PyType_Lookup fallback + GetDictPtr dict-less arm), value_conv.rs
  (type-token payload readback), tests/ce_t5small_units.rs (corrected
  bare-object assertion)

## Evidence
- RED baseline: .scratch/dictface-red-baseline.log (all three rows)
- GREEN: `CE_S1_LEGS=t5small` → PASS; full battery 28/0/5-expected-red
- A/B guard: bufferslot + nd legs verified PASS→PASS after the private-root
  correction (the shared-root variant FAILED them); pydantic_diff divergence
  rows byte-IDENTICAL base-vs-fix (no movement in the sibling leg)
