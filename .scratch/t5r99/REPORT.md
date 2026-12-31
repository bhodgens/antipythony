# T5 R99 report — gh #600 (append-only, written EARLY)

- Round: R99 (the cast-method VALUE-SHAPE round: census the oracle's
  OBJECT-family dt_slots+0x60 cast ArrayMethod; mirror its shape onto
  our OBJECT meta's dt_slots+0x60; clear the GCSFC pc=0 fault; drive
  the all-faces-ON probe toward NUMPY-OK).
- Base: origin/main 9c3df4424 (R98). Worktree /Volumes/tmp/apwt/t5r99,
  branch fix/t5-r99, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r99.
- Oracle /opt/homebrew/bin/python3.14.
- STATUS: (appending)

## CENSUS (2026-12-28, oracle live ctypes + stock .so disasm, FIRST-HAND)

- stock .so re-verified LIVE at census time:
  700142acddf37729 (the full 700142ac...f65 sha; census script
  /tmp/r99_oracle_census.py, kept).
- THE ORACLE'S OBJECT dt_slots+0x60 (the word the same-meta shortcut
  @0xe5f64 hands GCSFC as the "impl"):
  - value = 0x1056ae600 — a REAL PyArrayMethodObject (ob_type =
    base+0x300a40 PyArrayMethod_Type), NOT the meta, NOT a descr.
  - DECODED LIVE (R94 layout): name = "object_to_object_cast",
    nin=nout=1, casting=0x0 (NPY_SAME_KIND_CASTING), flags=0x5
    (REQUIRES_PYAPI|SUPPORTS_UNALIGNED),
    +0x38 resolve_descriptors = base+0xd8844
    (_default_resolve_descriptors),
    +0x40 get_strided_loop = base+0xeb500
    (_object_to_object_get_loop — the +0x38 GCSFC blrs and it is a
    REAL fn on the oracle), all loop fields 0, wrapped_* 0.
  - GCSFC's contract verified from disasm: @0xe66f4
    `ldr x8,[x0,#0x38]; blr x8` @0xe6700 — the +0x38 of the ANSWER
    (resolve_descriptors) is the blr target; on the oracle it is
    base+0xd8844; on our image the shortcut answered THE META whose
    +0x38 is 0 (the wrap fn's own `stp x8, xzr,[x22,#0x30]` half).
- THE FAMILY MAP (every legacy family carries a REAL method at +0x60):
  OBJECT  +0x60 = object_to_object_cast (the decode above)
  FLOAT32 +0x60 = numeric_copy_or_byteswap (+0x38
    _legacy_same_dtype_resolve_descriptors 0xe8e90, +0x40
    _get_byteswap_loop 0xe9194)
  LONGDOUBLE same shape as FLOAT32 (numeric_copy_or_byteswap)
  LONG/CLONGDOUBLE/STR/VOID/DATETIME all carry non-zero +0x60
  (0x10569eb80 / 0x1056a6290 / 0x1056ae4a0 / 0x1056ae550 /
  0x1056ae6b0 — every one a distinct heap ArrayMethod).
- THE WRITER (stock .so disasm, first-hand — WHO fills +0x60):
  dtypemeta_initialize_struct_from_spec @0x10809c ZEROES +0x60
  (`str xzr,[x8,#0x60]` @0x10816c) and NEVER fills it.
  dtypemeta_wrap_legacy_descriptor @0x108608 NEVER writes +0x60
  (full-body scan: the 0x178 memcpy tail @0x108798, the four slot
  words @0x1087b4-0x1087f0, the OBJECT-family band @0x1087a4-0x1087ec
  — no +0x60 store anywhere).
  THE WRITER IS THE POST-WRAP SAME-DTYPE CAST REGISTRATION @0x1088ec:
  `GetCastingImpl(x20, x20)` fires at the END of the OBJECT-family
  wrap branch — with +0x68 (the castingimpls dict) empty this
  RECURSES into the fallback band, which allocates
  object_to_object_cast and stores it into dt_slots+0x60 (the
  in-process cache numpy builds lazily per family). THIS IS THE
  REGISTRATION-MIRROR SEAM: numpy's own same-dtype cast product,
  produced by numpy's own code path, consumed by numpy's own
  GetCastingImpl shortcut.


## FACE LANDED: APX_CE_R99_CASTMETHOD (default-OFF) — the same-dtype
## cast-method VALUE-SHAPE mirror (r99_castmethod.rs new; numpy_image.rs
## +1 symbol (want[14] _default_resolve_descriptors, fallback 0xd8844);
## lib.rs +1 mod; exports_containers.rs BOTH SetItem arms (the main
## PyDict_SetItem casting-dict receiver + the pydict_setitem_served
## walk_slots-casting twin — the R92 twin pattern)).
- The mirror: when a cast registration crosses either arm, derive
  ds = [key_descr -> +0x8 ob_type meta -> +0x3c8], prove the item is a
  REAL numpy cast ArrayMethod (+0x38 == base+_default_resolve_descriptors
  AND +0x40 a plausible in-image fn — the census pair), and store the
  SAME BLOCK into [ds+0x60] via probe_store_u64 — clobbering ONLY the
  census-named wrong-shape word (the meta itself) or filling a zero.
  numpy's own block, numpy's own registration order; NEVER synthesized
  (DNR-21 respected: this is the registration mirror — the identical
  store numpy's own same-dtype arm performs on a healthy image).
- Census diagnostic arm APX_CE_R99_TRACE (r99_castmethod::census_ds).


## THE SEAM HUNT + THE ROOT-CAUSE DISCOVERY (2026-12-28, live A/B chains)

- THE SETITEM ROUTE PROVED UNREACHABLE (r99_on3/on4, gated traces):
  numpy's AddCastingImplementation items cross our PyDict_SetItem
  export as MINTED HANDLES (0x400-stride blocks), not raw impl
  blocks — no impl-shaped item ever crosses (implish census 0 rows),
  so a SetItem-side value-identity mirror cannot fire. The first
  draft mirror (both arms) NEVER fired: 0 r99 lines with trace on.
- THE IN-IMAGE PRODUCT CENSUS (the fault-handler R99 arm, live):
  base+0x32d6a0 = object_to_any_cast and base+0x32d6a8 =
  any_to_object_cast are POPULATED ON OUR IMAGE (numpy's own
  InitializeCasts products; +0x38/+0x40 real fn words:
  object_to_any_resolve_descriptors 0xeb718 / _get_loop 0x10d49c) —
  numpy built them through its own __PyObject_New during PyInit.
- THE SHORTCUT-REPAIR FACE LANDED (APX_CE_R99_CASTMETHOD, default-OFF;
  r99_castmethod::repair_shortcut_shape + repair_sweep): walk the 24
  band descr statics (base+0x2f4ed0+0x78*k, word0-tag gated), meta =
  [stat+0x8] (the wrap fn's own `str x20,[descr+0x8]` @0x1088cc
  product), ds = [meta+0x3c8]; when [ds+0x60] carries a NON-ArrayMethod
  word (its +0x38 not a plausible fn — the census fault author),
  store numpy's OWN object_to_any_cast into [ds+0x60]
  (probe_store_u64; never clobbers a real ArrayMethod). Driven from
  the PyDict_GetItemRef entry (the once-sweep + a capped per-key
  probe). LIVE: 5 repairs fired (4 sweep + 1 zero-fill) — the census
  line CONFIRMS the wall meta's ds+0x60 = object_to_any_cast after
  the repair.
- THE ROOT CAUSE OF THE REMAINING pc=0 (THE R99 ROUND'S HEADLINE
  FINDING): with ds+0x60 repaired, the run STILL died at
  GCSFC+0x43 with x0 = A WRAP-PRODUCT META (word0 = base+discover
  band, ob_type = PyArrayDTypeMeta_Type, +0x38 = 0) — the shortcut
  was no longer the author. THE AUTHOR IS THE R98 FACE'S LOOKUP HALF
  RUNNING ON THE WRONG RECEIVER: GetCastingImpl's dict path asks
  GetItemRef([from_ds+0x68], TO_META) — the to-leg key IS a
  wrap-product META matching the R98 shape gate, so the ungated
  mirror-shape lookup served THE GPTD ROW VALUE (the registered meta)
  as the CASTING IMPL. GCSFC blr'd [meta+0x38] = 0. THE R98 REPORT'S
  OWN decode said it: 'GCSFC's x0 is GetCastingImpl's ANSWER' — the
  answer came from OUR mirror on a casting-dict receiver, not from
  the gptd walk.
- THE FIX: ONE RECEIVER-GATE CLAUSE on the R98 mirror-shape lookup
  (mp == gptd_dict_word()) — the mirror may answer ONLY the
  __global_pytype_to_type_dict receiver (the dtype walk); a casting
  dict's value must be an impl, never a meta.

## A/B PROOF (fenced, scrubbed env, same binary; posture = the R98
## advancing set + R98 mirror + R99 face)

- FACE OFF (R98 mirror ON, R99 off, the receiver gate active):
  rc=1 standing wall — NoneType*NoneType at numpy/__init__.py:822,
  the 2 gptd MISS rows back (the receiver gate removed the wrongful
  casting-dict answers; the wall returns to the pre-R98-lookup
  posture, no signal exit).
- FACE ON (R98 mirror + R99 face): **THE GCSFC pc=0 FAULT IS
  CLEARED** — 0 signal exits; the run reaches numpy/__init__.py:822
  _sanity_check and x.dot(x) executes; the stop is the STANDING
  VALUE-LEVEL wall: `TypeError: unsupported operand type(s) for *:
  'NoneType' and 'NoneType'` — the R95/R96/R97 wall, reached
  deterministically. The R98-introduced cast-band crash is GONE.
- READING: the R98 face caused a REGRESSION (the ungated lookup turned
  the standing TypeError wall into a deterministic pc=0 crash) and the
  R99 receiver gate REPAIRED the R98 face back past it — with the
  ds+0x60 shortcut repairs ALSO landed, the posture is back at the
  standing wall with the gptd MIRROR-HIT functioning as designed (the
  dtype walk consumes the registered meta; the cast band runs clean).

## VERIFICATION SWEEP (in flight / recorded)

- Consecutive all-faces-ON fenced probes (R98 mirror + R99 face +
  receiver gate): 4/4 clean rc=1 at the standing NoneType*NoneType
  wall, ZERO signal exits (r99_on14 + r99_on_2/3/4 + the committed-binary ON5 re-run = 5 consecutive clean ON probes; the OFF4 committed-binary control also clean rc=1 at the same wall).
- Default posture (scrubbed env): byte-identical standing
  Cannot-interpret wall (rc=1; the R99 face is default-OFF).
- Stock .so re-verified at battery close:
  700142acddf3772983e5815b2cfa639ee70a053dfbb084f02c5ca5de24406f65.
- DTYPES BAND: oracle 17 == 17 (numpy 2.4.3, live). Product, default
  posture: UNREACHABLE — import dies at _sanity_check's ones(2,
  dtype=float32) before the first band row (the standing wall; the
  same record as R91-R98).

## BATTERY (final; committed binary c270b3769 / sha 225c8e633587143a,
## mtime > newest source edit, fmt --check rc=0 pre-build, serialized
## one-suite-at-a-time, scrubbed env, release)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11 passed; 0 failed |
| t5_strdtype_differential | 11 passed; 0 failed |
| t5_addtype_differential | 10 passed; 0 failed |
| t5_npband_differential | 10 passed; 0 failed |
| t5_r50_slotwrap_differential | 11 passed; 0 failed |
| t5_r53_scalarmethod_differential | 11 passed; 0 failed |
| t5_r55_cpudispatch_differential | 10 passed; 0 failed |
| t5_r56_unionsub_differential | 12 passed; 0 failed |
| t5_r58_issubtype_differential | 11 passed; 0 failed |
| t5_r59_rewire_differential | 11 passed; 0 failed |

EFFECTIVE 108/0, zero signal exits.

## COMMIT (final)

- **c270b3769231445b44559c06d8bba36c285757bd** on **fix/t5-r99**
  (5 files, +456/-1; fmt-clean verified BEFORE the build that was
  probed; ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag — the new unsafe
  words are the read_unaligned shape-gated probes + probe_store_u64-
  guarded stores, campaign posture; binary sha 225c8e633587143a,
  mtime > newest source edit; strings-verified carrying the face).
- Worktree /Volumes/tmp/apwt/t5r99 kept; nothing to main
  (origin/main..HEAD = 1 commit, base 9c3df4424 = R98 tip).

## DO-NOT-RELAND LEDGER (new entries for the consolidated ledger)

- INS-09 (R99): the SetItem-side cast-impl value-identity mirror —
  UNREACHABLE on this image: numpy's AddCastingImplementation items
  cross our PyDict_SetItem export as minted handles (0x400-stride
  blocks), never as raw impl blocks; no impl-shaped item ever crossed
  (implish census 0 rows, r99_on3/on6/on8). Keep the code
  (is_cast_array_method + the twin-arm riders are the seam contract);
  do not re-price a SetItem-identity lever for the casting band.
- THE RECEIVER GATE (R99's fix to the R98 face) is now LOAD-BEARING
  on the R98 mirror arm: the R98 mirror-shape lookup MUST keep
  `mp == gptd_dict_word()` — ungated it serves metas into casting
  dicts and reintroduces the pc=0 GCSFC fault deterministically.

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0 (the posture
  reaches the STANDING R95-era VALUE wall — NoneType*NoneType at
  numpy/__init__.py:822 — deterministically, 4/4 consecutive fenced
  probes, 0 signal exits; the wall itself remains uncleared). ALL
  GATES STAY OFF.
- DELIVERED this round:
  1. THE CENSUS with ctypes+disasm proof (the oracle OBJECT
     ds+0x60 = object_to_object_cast fully decoded; the family map;
     the writer named to numpy's same-dtype AddCastingImplementation
     arm @0xe8db4..0xe8e20; init_from_spec zeroes +0x60, the wrap fn
     never writes it; GCSFC's blr contract = the ANSWER's +0x38).
  2. THE FACE on branch fix/t5-r99 (APX_CE_R99_CASTMETHOD
     default-OFF: the shortcut-shape repair + the one-time sweep +
     the SetItem twin arms + the census diagnostic) AND the one-gate
     RECEIVER-CLAUSE fix to the R98 mirror lookup.
  3. THE A/B PROOF: OFF = standing wall (2 gptd MISS rows); ON =
     THE GCSFC pc=0 FAULT CLEARED (0 signal exits 4/4; the R98
     round's crash is gone; the posture is back at the standing
     value-level wall with x.dot(x) executing).
  4. THE ROOT CAUSE of the R98 crash NAMED byte-exact: the R98
     mirror-shape lookup answered casting-dict lookups (key = the
     to-leg META) with the gptd row value — a meta handed to GCSFC
     as the impl; [meta+0x38] = 0 -> pc=0. (The R98 report's own
     'GCSFC's x0 is the ANSWER' decode, now with the answer's
     provenance.)
  5. BATTERY 108/0 serialized; dtypes band oracle 17==17 recorded
     (product unreachable — the standing wall); stock .so 700142ac
     re-verified; default posture byte-identical.
- NOT delivered (honest): no gate flips, no NUMPY-OK, no >=10-clean
  proof — the standing NoneType*NoneType wall remains the next
  round's target (the R95/R96/R97 pricing: the dot RESULT crossing;
  note the cast band and the gptd walk are now clean under
  R98+R99+receiver-gate, so the wall is isolated to the result
  round-trip).
