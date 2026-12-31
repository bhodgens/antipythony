# sl-array continuation lane — findings ledger (2026-12-18)

## WIP audit verdict (sl-array2 salvage)
- array.rs (1878 lines) + 11-file wiring: SOUND core design (Opaque
  "array.array" + <tc>/<isz>/<data> attrs, class_ref precedent gh #316).
  No fundamental breakage; salvage completed rather than restarted.
- Last lane's unfinished row type(A('i')).__name__ == 'array': FIXED at
  interp.rs UserClass `type`-call inline arm (memoryview twin spot) — the
  builtin_type/class_protocol arms never saw this route.
- Suite absent at inheritance: crates/ap-run/tests/array_differential.rs
  authored from truth.md (22 tests) -> 22/22 green vs live oracle.

## Extra differential fixes landed in this lane (beyond the row)
1. index(x, lo, hi): searches the WINDOW (find_eq_at over lo..hi), was
   global-first-then-filter (h.index(5,1) -> 2).
2. ctor memoryview init: consumes DECODED ELEMENTS per view format
   (probe12 matrix: A('i',mv(b'8B')) -> [1,0,0,0,2,0,0,0]).
3. overflow dialect matrix rewritten to live-probe10/13 cascade
   (b 65536 -> signed short text; 2**63 band -> C long; I -> unsigned int;
   L/Q accept >i64; negatives per-code).
4. mv_cast byte-SPAN domain (cast('B') over a format-'i' view -> 8 bytes;
   buffers.rs).
5. memoryview iter/tolist decode per format (list(mv(A('i',[7,8]))) ->
   [7,8]; buffers.rs mv_elements + native_iter arm).
6. getitem huge index -> IndexError "cannot fit 'int' into an index-sized
   integer".
7. __iadd__ non-array text: can only extend array with array ("X").
8. __imul__ non-int text: 'float' object cannot be interpreted as an
   integer (the * op keeps multiply-sequence).
9. tounicode/fromunicode on non-unicode tc: ValueError "tounicode() may
   only be called on unicode type arrays ('u' or 'w')" (methods EXIST).
10. tofile/fromfile IMPLEMENTED via file-object write/read (probe6/7
    BytesIO round-trip; short read -> misalign ValueError).
11. class __doc__ + module __doc__ byte-exact (oracle-dumped consts).
12. dir(array.array) == dir(instance) == 62-name pinned table (builtins
    arm).
13. import_star honors __all__ (importer.rs) — UNBLOCKED the next T4 S5
    wall: asyncio/subprocess.py `import subprocess` leaked through
    `from .subprocess import *`?? (asyncio/__init__ lines 8-18) shadowing
    the asyncio.subprocess SUBMODULE; anyio:2570 died with "module
    'subprocess' has no attribute 'SubprocessStreamProtocol'".

## T4 ladder status (release bin /Volumes/tmp/aptarget/sl-array/release/antipythony)
- S5 now passes import array (gh #483 floor DONE: array('i') ctor + append
  + array('i', filenos) all live-green inside anyio import chain).
- NEW STOP (post-array, NOT array.rs): `async with BlockingPortal()` ->
  TypeError 'does not support the context manager protocol (missed
  __exit__)'. Minimal repro: ANY user class with only __aenter__/__aexit__
  under `async with` fails on this tip (p_acm.py). ASYNC context-manager
  protocol gap — successor wall, engine-side (tasks.py driver never
  reaches __aenter__).
- Pickle OUT (documented); module __file__ label rides vendored posture
  (engine-wide, binascii twin identical); DeprecationWarning for 'u' not
  emitted (documented deviation).

## Gates ledger (FINAL, post import_star + fmt; helper rebuilt each stale)
lib 37/0, array_differential 22/0, gh228 20/0, import_differential 15/0,
import_guard 17/0, import_relative_levels 9/0, gh222 17/0, method_surface
42/0, classes_differential 37/0, proptype 31/0, dict_rebind 24/0, gh460
memoryview 9/0, gh457 16/0, gh266 11+11/0, fused_hashlib 17/0, gh365 12/0,
gh359 10/0, stdlib_modules 60/0. cargo fmt --check clean ap-obj/ap-run/ap-cli.

## Corpus delta vs 244/257 baseline (109b96ed re-gate)
OURS 243/257: identical fail set + T130-concurrent-gen-pull.
- s026_typing_runtime = #491 (pending in another lane) — baseline-shared.
- T130: ap-conform-harness TIMEOUT red — reproduces IDENTICALLY on the
  baseline sl-t12re release binary (timeouts:1) and is byte-exact when run
  directly (3/3). Pre-existing harness timing, NOT this lane.
- The baseline-12 shared reds (c002/c030/c031/e002/e014/f33/s016/s025/
  s036/s047/tb001/T109) all reproduce; values 53/53 (hash-sensitive band
  re-verified — ap-obj dict/hash touched).
=> ZERO new array/import_star-attributable corpus reds.

## T4 LADDER FINAL VERDICT: NOT CLOSED (new wall named)
- Bin: /Volumes/tmp/aptarget/sl-array/release/antipythony (fresh 06:33
  rebuild, array WIP + all 13 lane fixes + import_star in).
- Runs F1/F2: 2/2 byte-identical — out sha 1e9b3ee6c252ef614aa357f3cda1ca66
  8bb5449283eb6505fdde7175a1f1a7d9, err sha 09fda46dce198adc6df8bab45696f5c4
  d60660a74d3393c817bc02581bdd8612 (logs/final-F{1,2}.{out,err} in
  .scratch/t4gateF).
- LADDER: S1 OK, S2 OK, S3 OK, S4 OK routes[5 paths], S5-import OK
  (TestClient imports), request-phase stops at:
  anyio/from_thread.py:629 `async with BlockingPortal() as portal_` ->
  TypeError 'BlockingPortal' object does not support the context manager
  protocol (missed __exit__ method).
- The ARRAY WALL (gh #483 floor) is CLEARED: S3 anyio imports through
  `import array` + S5 reaches `array.array('i')` usage sites green
  (drivers/x_array, x_arr2 + floor probe byte-exact vs oracle).
- NEW STOP (pre-existing, NOT array.rs): async context-manager protocol
  (async with) is UNIMPLEMENTED engine-wide — no SETUP_ASYNC/BEFORE_ASYNC_WITH
  handling in any crate; minimal repro p_acm.py (bare class with
  __aenter__/__aexit__ fails on tip AND base posture). Successor lane:
  "async with" opcode/await face (anyio portal chain S5 remainder).
