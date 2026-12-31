# T5 R78 report — descr->typeobj wire + R77b proto-block repair (gh #600)

- Round: R78. Worktree `/Volumes/tmp/apwt/t5r78`, branch `fix/t5-r78` (base `f3021c56` = origin/main), `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r78`.
- **Commit: `6b7173aa`** on `fix/t5-r78` (2 files, +147; ALLOW_UNSAFE_COMMIT + `[unsafe-ok:]` tag; nothing pushed to main).
- Binary: `/Volumes/tmp/aptarget/t5r78/release/antipythony` (fresh, mtime-verified every posture run).
- numpy: `/Users/caimlas/.venv` python3.14 numpy 2.4.3, stock `.so` sha256 prefix **`700142ac`** re-verified unchanged after every run (READ-ONLY all round: fence-run only).
- All probe runs via `fence-run.sh` (ABS, `ANTIPTYHONY_PATH` sys.path injection); `APX_CE*` scrubbed per run; waves explicitly opt-in.

## Landed faces (all default-OFF)

1. **`wire_numpy_band_typeobj`** (state.rs, env `APX_CE_R78_TYPEOBJ`) — for each of the 24 tagged band descr statics (base+0x2f4ed0 + 0x78k, word0 == 0x50000c0000000), wire `[stat+0x10] -> base+pylong_arrtype` when the live word is 0, shape-gated target (word0 tag + tp_name cstr-plausible). Invoked **pre-PyInit** at the early anchor (exports_dlopen.rs, before `set_typeinfo`'s wraps run inside `_multiarray_umath_exec`) and re-asserted at the identity-pack seam. Live: `repaired=0 skipped_ro=0` — the 24 statics already carry non-zero typeobj (early anchor + seam, both measured); the face is the static-band safety net.
2. **R63 copy typeobj seed** (state.rs, rides `APX_CE_R63_WRITABLE_DESCR`) — at copy mint, when `[copy+0x10] == 0`, wire it from the static's live `+0x10` (probe-gated).
3. **R77b `repair_wrap_proto_blocks` re-enabled** (env `APX_CE_R77_PROTOBLOCK`, opt-in as before) — now sequenced AFTER face 1 in the fallback arm, so the tag-word0 heap-block repair never runs against an unwired typeobj band.

## The wrap+0x15c hole — ground truth (lldb, first-hand)

- Fault: `EXC_BAD_ACCESS address=0x0` at `dtypemeta_wrap_legacy_descriptor+0x15c` (so+0x108764), `ldr w9,[x8]` after `ldr x8,[x21,#0x10]` — the descr->typeobj read feeding the `lsr #30 <= 2` immortal check @0x108768.
- **x21 at fault = `0x726ad11a0` / `0xb04898730` (heap, outside the image)** — a numpy-MINTED heap descr: word0 = refcnt 2, +0x8 (ob_type) = **0**, +0x10 (typeobj) = **0**, +0x18/+0x28 = PAC-signed pointers. NOT the band statics.
- Instruction decode confirmed: set_typeinfo loads descr from the 0x2f5a10 cell table (file cells point at the 0x2f4ed0 statics — `cell@0x2f5a10 = 0x2f4ed0`), so the heap descr reached the wrap through a mid-exec handout.
- The brief's "wire descr->typeobj to a passing-word0 block" was implemented against the STATIC band (correct target, statics verified live) — the actual faulting descr is a **zero-ob_type numpy-minted heap descr**, a different object. Root cause of the MINTER is priced **R79**.

## A/B bisect table (fence-run, inner RC, all fresh-binary)

| Posture | RC | Outcome |
|---|---|---|
| default (no faces) | 1 | named wall `Cannot interpret 'numpy.float32'` (3/3 reproducible, byte-identical to landed main) |
| **A** = R59+R62+R63 | 1 | **NEW NAMED WALL — `_sanity_check` line 822 reached**: `empty(float32)` + `float32(2.0)` execute, then `x.dot(x)` → `AttributeError: type object 'heaptype' has no attribute 'dot'` (3/3 reproducible) — deepest wall of the campaign |
| B = R65+R66 (±A) | 1 | TypeError (B alone); A+B also RC=1 |
| C = R69+R71 | 1 | TypeError |
| D = R76+R77 alone | 1 | TypeError (the R77 landed posture) |
| E = R78_TYPEOBJ+R77b PROTOBLOCK | 1 | TypeError |
| **A+D** | **139** | SIGSEGV at wrap+0x15c — the heap-descr typeobj fault above (bisected: R59+D and R63+D each crash; R62+D does not) |
| all 12+2 faces ON | 139 | same SIGSEGV profile |

Interaction priced R79: with A's descr-chain restructure live, D's meta-face re-seed makes numpy mint a zero-ob_type heap descr mid-exec and hand it to `set_typeinfo`'s wrap. The pack-band immortal-tag blr source is NOT eliminated this round (the R77b repair can't safely run until the minter is fixed).

## Honest gate statement

- **NUMPY-OK: NO.** Gate flips: **NONE** (honesty rule — zero clean all-faces-ON probes; default posture byte-identical re-verified).
- dtypes band NOT run; the 10 T5 suites NOT run; t5_npband NOT run.
- Named-progress stop (valid deliverable): the A-posture `_sanity_check` line-822 dot-dispatch wall + the R79-priced minter root-cause, on `fix/t5-r78` @ `6b7173aa`.

## R79 pricing

1. Root-cause the zero-ob_type heap-descr minter (find numpy's mint call in the A+D trace; likely `PyArray_DescrNew`-family reached with an unwired source descr after R59/R63 restructure).
2. Wire `ndarray.dot` method dispatch for the heaptype class (the A-posture wall) — the method-table faces class (R71 armethods extension to ndarray's tp_methods).
3. Only after both: re-enable the full face set, then the all-faces-ON probe drive toward NUMPY-OK, then the >=10-clean gate protocol.
