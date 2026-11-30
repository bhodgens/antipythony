# NEXT-T5-RELSGV — the RELEASE-only silent SIGSEGV root-caused + fixed; the
# immortal-singleton ob_type-word face; torch chain PAST the bool-caster wall
# 3/3 (named AttributeError stop, deeper than the cpp_function RuntimeError
# wall); release-chain smoke is now a CI gate.

Leaf T5-RELSGV (main checkout, base main @ 3b663f78).

## The diagnosis (parent-reported: release rc=-11 silent 3/3, debug clean)

FIRST correction to the parent report: on the tip binaries BOTH profiles
crashed. Debug AND release ap-run-eval both died in the pybind
`type_caster<bool>` walk (the parent's "debug reaches _ctypes" was from a
stale debug binary — rebuilt binaries both crashed). The .ips (12:11 batch)
showed the PRE-fix state: `error_fetch_and_normalize` walking
`Py_TYPE(obj)->tp_flags` at `0xaf` — a CeKind-discriminant ob_type word
derefed as a pointer. Bisect NOT needed: the crash is the gh #65 bool-caster
wall (present since 60845ff9's singleton face), and lldb pinned the exact
release crash: `load_type<bool>` +144 `ldr x9, [x9, #0x48]` with
`x9 = tp_as_number` garbage — the Py_True identity fast path MISSING.

## Root cause (two layers, both opt-mode-dependent UB in the singleton face)

1. **The exported `_Py_TrueStruct`/`_Py_FalseStruct`/`_Py_NoneStruct` were
   POINTER CELLS** (AtomicUsize statics holding Box'd CeObjects elsewhere on
   the heap). CPython's ABI contract: `Py_True` IS `&_Py_TrueStruct` — the
   symbol address IS the object. pybind's `load_type<bool>` (cast.h) does
   `src.ptr() == Py_True` with Py_True = the GOT-loaded SYMBOL ADDRESS.
   Our heap object never equaled the cell address → the fast path missed
   EVERY compare → the caster always fell through to
   `Py_TYPE(src)->tp_as_number->nb_bool`.
2. **`Py_TYPE(src)` was a CeKind discriminant in an under-padded word.**
   `state::immortal()` minted via `Box::new(CeObject{..})` — Box::new does
   NOT zero struct PADDING (7 bytes above the 1-byte CeKind enum at +0x8).
   Debug malloc zeroes (read as 1 → 0x61 SIGSEGV family, gh #65); RELEASE
   heap residue made the word a garbage pointer (lldb: word1 = 0x10005c101 —
   TEXT code bytes) → tp_as_number = code garbage → nb_bool load → SEGV at
   0x4252800060911b6c, BEFORE any output (stdout unflushed at abort).

## The fix (root, not symptom)

- `state.rs`: `_Py_NoneStruct`/`_Py_TrueStruct`/`_Py_FalseStruct` are now
  INLINE `Singleton(CeObject)` statics (static memory ⇒ zeroed padding,
  zero heap residue); `py_none/py_true/py_false` return the statics'
  ADDRESSES (identity economy: the address IS the singleton; first touch
  registers in the minted set + patches the ob_type word to the layout-cell
  face). exports_t5small drops the three pub_cell stores (one owner now).
- **The ob_type WORD face, everywhere**: `CeObject.ob_type` is now
  `AtomicU64` carrying the kind's LAYOUT TYPE-CELL address
  (`kind_cell_word`: Bool→PyBool_Type, List→PyList_Type, ... via the R14
  alias table) — every C-consumer Py_TYPE walk lands on a real type cell.
  The CeKind discriminant is recovered by the reverse map
  (`kind_of_word`) or the payload; the 4 ob_type-discriminant read sites
  (type_name, 2×None checks, errtb Str check) migrated. This killed the
  SECOND crash of the session (the tuple caster walking a List handle's
  discriminant-6 word at `make_new_python_type` in initONNXBindings) and
  every sibling of that class.
- **Registry-exact block faces**: with every mint carrying the same cell
  words, the str/module block shape sniffs became ambiguous (a plain Str
  mint borrowed as a PyASCIIObject read its RefCell flag as the length →
  "attribute name must be string, not 'NULL'"; a plain Module mint as a
  PyModuleObject head → SetAttr NULL-value). `is_pystr_block` /
  `is_pymodule_block` now consult mint-time registries (exact), and the
  foreign-type sniff excludes plain Type mints (`type_tokens` registry —
  their cell word IS the PyType_Type cell, identical to a foreign
  PyTypeObject).

## The new chain position (mtime-verified release binary, 12:49 MST)

PAST: bool caster → tuple caster → make_new_python_type → enum_
TensorProto_DataType → initONNXBindings → initModule completes → numpy
import chain runs inside torch/__init__ →
**`AttributeError: 'object' object has no attribute '__name__'`**
(torch 159 `from . import _rocm_init` → typing.py _BaseGenericAlias walk on
an opaque CeObject face — STRUCTURAL next wall: opaque handles need a real
class-object __name__ surface). rc=0 3/3, named stop, stderr traceback.

This is DEEPER than the pre-cppfn rtld wall (`RuntimeError:
cpp_function::cpp_function(): Could not allocate function object` —
hundreds of pybind cpp_function mints + the whole numpy import chain now
complete).

## THE GATE (first-hand)

- RELEASE binary mtime-verified 12:49: torch chain rc=0 3/3, named stop
  (TORCH-STOP AttributeError), stdout PROBE markers — NOT silent.
- Debug (12:48): same named stop rc=0 3/3 — no debug regression.
- `cargo test -p ap-ce`: **55 passed / 0 failed** (5 suites).
- `cargo test -p ap-run`: **267 passed / 0 failed** EXCLUDING tier_seam
  (3 tests REFUSED by their own host memory-pressure preflight — an 18GB
  external lmstudio node holds the RAM; same refusal class documented in
  NEXT-T5-CPPFN, machine condition NOT code; tier_mode_differential, the
  same-shape gate, is GREEN 3/0 in ap-cli).
- Prior differentials byte-exact (debug bins, first-hand):
  t5_forkexec **10/0**, t5_ctypes **7/0**, t5_openfd **2/0**, t5_cppfn
  **2/0**, build_ext geom+spike+twiceconv **8/0**, tier_mode **3/0**,
  stdlib **48/0**.
- NEW PIN `t5_release_chain_smoke` (ap-cli): runs the RELEASE binary on a
  20-line torch-shaped probe, asserts exit-by-code + PROBE-START + PROBE-END.
  VERIFIED BOTH WAYS: green on the fixed release binary; RED (failed with
  "died BY SIGNAL") against a signal-dying stub binary.

## Honest gaps

- The torch chain's NEXT wall: opaque/Instance handles need `__name__` (a
  real class-object face for foreign pybind types exposed to Python) —
  structural, filed as the follow-on.
- tier_seam 3/3 could not run this session (host memory preflight; external
  lmstudio load). tier_mode 3/0 covers the seam behaviorally.
- `kind_of_word` maps both Instance and Opaque onto the BaseObject cell
  (shared face) — kind recovery for those two rides the payload. Fine
  today (payload always present on plain mints); revisit if a C consumer
  ever needs to distinguish them by ob_type alone.
- GOTCHA re-confirmed: cargo did NOT rebuild the ap-cli test deps after
  ap-ce edits until a lib.rs content change — the build_ext 3 failures on
  the first differential run were the STALE debug binary (SIGSEGV rc=139),
  not a code regression.
