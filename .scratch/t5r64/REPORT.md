# T5 R64 (gh #600) — the wrap-write extent MEASURED; the writable copy re-shaped; probe posture named

STATUS: NAMED-EXTENT PROGRESS STOP — the extent question R63 priced is CLOSED
with disasm ground truth, the R63 v2 copy's actual defect is identified (it was
OVER-LONG, not head-only), the copy face is fixed and committed env-gated OFF,
and the three-face probe posture is measured UNSTABLE (5/7 SEGV / 2/7 clean
TypeError — ASLR/registry-order dependent). **GATE NOT FLIPPED (HONESTY RULE);
NUMPY-OK NOT REACHED; 0 consecutive clean REWIRE-ON probes.**

Branch: fix/t5-r64 @ 283fa2f6 (parent: origin/main 89d05f2d, verified).
Worktree: /Volumes/tmp/apwt/t5r64; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r64.
Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Probe venv REBUILT this round
(the R63 venv was disposed): /Volumes/tmp/t5r64-venv, numpy 2.4.3,
`_multiarray_umath.cpython-314-darwin.so` sha256[:8] **700142ac STOCK**
(verified at venv creation and re-verified after probe rounds).
Report: /Users/caimlas/git/antipythony/.scratch/t5r64/REPORT.md (this file).

## THE MEASURED WRAP-WRITE EXTENT (disasm ground truth, closes R63's priced probe)

Full disasm: `.scratch/t5r64/wrap_disasm.txt`
(`dtypemeta_wrap_legacy_descriptor`, .so 0x108608). Register map: x21 = descr
arg, x23 = slots arg, x24/x25 = base/meta args, x22 = the wrap's own 0x1f8
dt_slots malloc, x20 = the wrap's own 0x3e8 meta malloc (memcpy'd 0x3e8 bytes
from `_dtypemeta_wrap_legacy_descriptor.prototype` @0x302080, then
PyType_Ready).

Writes through the DESCR pointer (x21) — the COMPLETE set:

| site | instruction | target |
|---|---|---|
| @0x1088cc | `str x20,[x21,#0x8]` | descr+0x8 (Py_SET_TYPE descr→meta) — THE ONLY descr store |
| @0x108760/0x10877c/0x108780/0x108880 | `ldr x8,[x21,#0x10]` → `str w9,[x8]` | NOT descr-relative: refcnt++ through [descr+0x10] (the meta the descr points to) |
| @0x108784/0x108820/0x108884/0x108a00 | `ldr w8,[x21,#0x1c]` | READ only (type_num) |

Every other store targets x22 (the wrap's own dt_slots: +0x0/+0x10/+0x20/+0x30/
+0x48/+0x120 fields; slots memcpy @0x108798 `memcpy(x22+0x70, x23, 0x178)` —
SRC = the CALLER's slots, DST = the wrap's own block, never the descr) or x20
(the wrap's own meta block: +0x18, +0x100, +0x3a8 = descr, +0x3b0/+0x3b8,
+0x3c0, +0x3c8 = dt_slots — via PyType_Ready and direct stores).

**THE EXTENT: exactly ONE word — [descr+0x8]. Nothing else in this function
ever stores through x21.**

### Consequence: the R63 v2 copy was OVER-LONG, not head-only

PyArray_Descr is **0x78 bytes** — the band stride (nm ground truth: BOOL
0x2f4ed0 → BYTE 0x2f4f48 = +0x78; FLOAT 0x2f5470 → DOUBLE 0x2f54e8 = +0x78).
The R63 v2 raw word-copy of 0x4d8 bytes from FLOAT_Descr therefore carried
bytes 0x78..0x4d8 = the NEXT NINE static descrs' words (DOUBLE, LONGDOUBLE,
CFLOAT, …), each holding static-immortal tag words (0x50000c0000000) and
dyld-chained-fixup-ENCODED words — the un-patched file shape, which are not
pointers on ANY loader until dyld's fixups patch the REAL band. numpy's wrap
walks through the copy's fields ([copy+0x10] → rc++ load, elsd words) and hits
that garbage → the R63 fix8 memcpy-loop fault far=0x1.

**THE R64 FIX** (state.rs `writable_descr_copy_for`, committed 283fa2f6,
env-gated OFF under APX_CE_R63_WRITABLE_DESCR as before): keep the 0x4d8
writable block — ANY store through the answered descr pointer stays inside our
block, which is the full-extent guarantee (the extent question's answer makes
0x78 sufficient for THIS wrap, but the guarantee is cheap and covers any
descendant store) — but copy ONLY the measured 0x78-byte struct verbatim from
the live patched static and ZERO 0x78..0x4d8. Over-walks past the struct's real
fields hit NULL (clean decline paths) instead of fixup-garbage (faults). Never
wire whole-band tails blindly (R58 hazard list): the zeroed tail is
intentionally inert.

## Round log

- [t0] Worktree cut (tip 89d05f2d verified); release build; venv rebuilt (numpy
  2.4.3, .so stock 700142ac); wrap disasm captured + extent decoded (above).
- [t1] Fenced probe, REWIRE+METACLASS+WRITABLE all ON + traces (probe1/probe2):
  the copy fires (int8 stat → copy minted, memoized; second answer reuses the
  SAME copy — identity preserved), reaches the END of the _add_newdocs band
  (_add_newdocs.py:6946, the file's last line — deeper than the R63 fix8
  crash), then **SEGV rc=139** (peak RSS ~32MB), 2/2. No fresh crash report on
  disk (crash reporter produced none for these runs).
- [t2] Extent fix landed (0x78 struct copy + zeroed tail); rebuild (caught a
  stale-binary race — background build landed BEFORE the patch; touch +
  rebuild; mtime-verified 08:18 > 08:12).
- [t3] Fenced probe with all three faces ON, no traces: **SEGV rc=139 3/3**,
  dying right after the last _add_newdocs line (the `_sanity_check` band:
  `ones(2, dtype=float32)` → `empty`), peak RSS 7-8MB.
- [t4] A/B: METACLASS+WRITABLE without REWIRE → clean TypeError
  `Cannot interpret '<class '__main__.numpy.float32'>' as a data type` RC=1
  (probe4; note the `__main__.numpy.float32` label — numpy's own
  `__init__.py` runs as `__main__` under our loader, a labeling artifact worth
  a separate look). All three faces ON → TypeError once (probe5), SEGV three
  times (ab0/1/2) — **NON-DETERMINISTIC at the seams** (5/7 SEGV / 2/7
  TypeError overall with all faces ON).
- [t5] Diagnostic added (APX_CE_R64_TRACE, exports_pydantic.rs): the
  decline-site word dump on IsSubtype queries whose b is neither
  &PyArrayDescr_TypeFull nor &PyArrayDTypeMeta_Type. FIRST-HAND DATA (r64trace
  runs): the failing runs' LAST query before the fault/end carries
  **a and b = OUR-heap blocks** — w0=0xffffffff (immortal-class refcnt word),
  +0x8 = a neighbor/self heap word, fa=0 fb=0, addresses moving per run
  (0x106b60418 / 0x107804470 / 0x102e98f60-class; one run's pair had a+0x8 ==
  b). One traced run crashed EARLIER (the `_array_converter` construction
  band, before any int8 singleton flow) — the seams move.
- [t6] ONE WEDGE NAMED (side finding): with FULL APX_CE_TRACE the run can WEDGE
  instead of crashing — a 0%-CPU park in
  `gc_register → flush_pending → collect_gen_guarded → edges_of →
  PyList::is_unboxed → pthread_mutex_lock` (sample-verified, two runs, both
  wedged 5-10 min with 0 CPU and frozen output). A self-deadlock class: a GC
  pass taking a mutex held elsewhere (the lock-discipline sweep applies). The
  trace eprintln volume is the trigger hypothesis (the same posture runs clean
  without APX_CE_TRACE); killed the wedged runs, noted for the lock sweep.
- [t7] Full battery re-run SERIALIZED on the committed tip: 10 suites,
  108/0 green (table below). fmt --all --check clean. .so stock 700142ac
  re-verified. Stray wedged processes killed; no leaks left running.

## THE NAMED NEXT QUESTION (priced continuation)

Which of OUR mint products are the a/b blocks numpy's scalar-conversion band
walks as types? Candidates: the r63_writable_descr copies themselves (a copy's
+0x8 = the live heap meta — matching one observed pair where a == a copy's
ob_type word), block_class_values static mints, or CeKind-tagged handles that
escaped into numpy's caches via an earlier face. The mechanism: numpy queries
`PyType_IsSubtype(heap_meta, X)` from __convert_from_any's
scalar-class band (@0x101760: IsSubtype(obj, PyGenericArrType_Type) — but X is
NOT the generic-arrtype static in the observed queries, it is a heap word), so
a REWRITTEN word (a face of ours storing a mint into a word numpy later loads
as a type pointer) is the leading hypothesis. Sharpen the R64 trace to also
dump `is_minted(b)` + the mint registry lookup for b, and symbolize the
caller (lr is heap-resident in the traced runs — a ce-bridge trampoline, so
walk the runtime frame instead).

## Probe verdicts (fenced runs, this round's binary 283fa2f6-tip build)

| posture | runs | result |
|---|---|---|
| default (no env) | 1 | clean TypeError `Cannot interpret …float32…` RC=1, no signal |
| REWIRE+METACLASS (no WRITABLE) | 1 | clean TypeError RC=1 (matches R63 named wall) |
| REWIRE+METACLASS+WRITABLE | 7 | 5× SEGV rc=139 (post-_add_newdocs band), 2× clean TypeError |
| REWIRE+METACLASS+WRITABLE+traces | 3 | 2× SEGV at the same band, 1× SEGV at _array_converter (earlier band) |

**HONESTY RULE HELD: no gate flip.** APX_CE_R59_REWIRE, APX_CE_R62_METACLASS,
APX_CE_R63_WRITABLE_DESCR all stay default-OFF; 0 consecutive clean
REWIRE-ON end-to-end probes. NUMPY-OK: not reached.

## Band gates (committed tip 283fa2f6, release, serialized — /tmp/battery.log table)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap | 11/0 |
| t5_r53_scalarmethod | 11/0 |
| t5_r55_cpudispatch | 10/0 |
| t5_r56_unionsub | 12/0 |
| t5_r58_issubtype | 11/0 |
| t5_r59_rewire | 11/0 |

**108 passed / 0 failed**, all run SERIALIZED (one cargo test at a time) on the
committed tip. dtypes band: unchanged posture (the band only registers past
the wall; the addtype pin's >=16 gate holds). `cargo fmt --all --check`
clean on the commit. Zero signal exits in the default posture. .so stock
700142ac re-verified after the battery.

## Commit

fix/t5-r64 @ 283fa2f6 (state.rs: the 0x78-struct writable copy; 
exports_pydantic.rs: the R64 decline-site trace; nothing to main; worktree kept).

## CONTINUATION (priced, in order)

1. NAME THE HEAP a/b BLOCKS: extend the R64 trace to dump `is_minted(a/b)` +
   the mint-registry lookup + the CeKind discriminant word for every declined
   query whose b is neither dtype-resolution target. Hypothesis: a face of
   ours stored a MINT into a word numpy later loads as a type pointer (the
   IsSubtype(heap_meta, heap_X) queries from __convert_from_any's
   scalar-class band @0x101760 — X is NOT the generic-arrtype static in the
   observed runs).
2. If the blocks are the r63_writable_descr copies leaking into type-pointer
   positions, re-derive which face hands the COPY where a TYPE is expected
   (the from_value singleton face answers descrs; a TYPE token answer must
   never be a descr block and vice versa — the R58 A/B hazard note).
3. Re-drive the three-face probe ONLY after the seams stabilize (the
   5/7-SEGV/2/7-TypeError split is ASLR/registry-order dependent —
   reproducibility first, then the >=10-clean-gate question).
4. Only after >=10 consecutive clean fenced all-faces-ON probes: flip the
   three gates default-ON; then the FULL #600 chain (the 10 T5 suites above +
   t5_npband + the version banner).
