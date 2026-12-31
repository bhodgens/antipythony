# T5 R80 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R80. Worktree `/Volumes/tmp/apwt/t5r80`, branch `fix/t5-r80`
  (base `5b224902` = origin/main, fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r80` (fresh; 46G free on /Volumes/tmp).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv numpy 2.4.3.
- All antipythony runs fenced (`fence-run.sh`); APX_CE_* scrubbed per run;
  binary mtime verified vs newest source edit before trusting any probe.

## HEADLINE (final round state)

**THE WRONG-CLASS DESCR HANDOFF IS NAMED END-TO-END AND THE WRITER IS
FIXED ON fix/t5-r80** (the R76 seventh-face static-band reseed clobbered
walk-band cells k=1/k=16 with the walk_slots shell; the guard landed;
the wrap+0x15c crash is GONE — the all-faces-ON probe now advances past
set_typeinfo/InitOperators into the array_empty converter band, a new
wall named to_value_impl+0x134c (far=0x4, x21=0x4 = a descr token that
round-trips to a non-pointer), deterministic 3/3.)

## 1. CALLER NAMED — the fp-chain walk (APX_CE_R79_FAULTPC + [r80] FPCHAIN)

Handler extension (exports_dlopen.rs): bounded 8-frame fp walk from
mcontext fp@0xF8 ([fp]=caller fp, [fp+8]=lr), dladdr image+offset per
frame, monotonicity-guarded. FULL all-faces-ON posture, 3/3:

```
[r79] FAULT: pc=wrap+0x15c far=0x0 esr=0x92000006 x21=HEAP
     x21 words: [0]=discover(base+0xd1038) +0x8=0 +0x10=0 (all later 0)
[r80] FPCHAIN: f0:.so!set_typeinfo+0x3f0   (so+0x930c = the wrap#2
               `cbz x0` after the Int8 `bl dtypemeta_wrap_legacy...`)
               f1:.so!_multiarray_umath_exec+0x840
               f2..f7: module_from_cpython_def → dlopen_and_run_pyinit
               → exec_found → import_from_module → exec_stmt → exec_block
```

THE CALLER: numpy's own `_set_typeinfo`, the Int8-family wrap (#2 of 24),
reached ONCE through the normal import cycle.

## 2. THE DESCR-SLOT WRITER — CAUGHT RED-HANDED, OUR OWN FACE

### 2a. numpy is innocent (disasm, first-hand)

- `_set_typeinfo` (so+0x8f1c) has EXACTLY 24 wrap `bl` sites; the descr
  arg is LOADED from its cell each time (`ldr x0,[x1],#0xc0` @0x92a0 for
  k=0; `ldr x0,[x8]` @0x92e8 for k=1); NOTHING is ever stored back into
  any cell; wrap #1 returning NULL branches to the fail tail (0xcd40) —
  the loop never runs k=1 after a failed k=0. CPython cannot pass a meta
  as the descr arg.
- The re-exec theory is DEAD: exec-slot census (env APX_CE_R80_TRACE,
  per-name Py_mod_exec counter) = `_multiarray_umath run=1`; the
  importer census shows zero duplicate execs of any module.

### 2b. THE CELL CENSUS (the catch)

New env-gated probe at the early anchor (after all pre-PyInit faces,
BEFORE PyInit): all 24 walk-band cells checked — a healthy cell holds an
in-band pointer whose word0 is the static-immortal tag. LIVE RESULT
(R63+R76 posture, deterministic):

```
[r80] CELL k=1  @0x…5a18 = 0x9e8c83400 SUSPECT
[r80] CELL k=16 @0x…5a90 = 0x9e8c83400 SUSPECT
[r80] cell census: 2 suspect of 24
[r79] FAULT: pc=wrap+0x15c … x21=0x9e8c83400   (THE SAME BLOCK)
```

Both clobbered cells hold the SAME heap block — the walk_slots shell
(word0 = discover, everything else 0 at this seam) — and that block is
exactly the descr numpy's wrap#2 faults on. OUR early-anchor face wrote
it; the writer ran BEFORE PyInit.

### 2c. THE WRITER, BY BYTE EXACT MATH

File-truth (xxd + nm, first-hand):
- descr head[k] = 0x2f4ed0 + k*0x78; cell[k] = 0x2f5a10 + k*8.
- **CDOUBLE_Descr = descr k=16 @0x2f5650; its +0x3c8 = 0x2f5a18 = CELL
  k=1 (the BYTE cell)**; **CLONGDOUBLE_Descr = k=17 @0x2f56c8; its
  +0x3c8 = 0x2f5a90 = CELL k=16** — the 0x78-stride overlap ONE LEVEL UP
  from R15's finding (R15 proved descr+0x3c8 lands in the NEXT descr's
  body; at k=16/17 that "next body" word IS a cell).
- The R76 seventh face ("static-band tag mirror", inside the Pack-family
  rescan in `writable_descr_copy_for`, gated APX_CE_R76_MIRROR_OFF)
  reseeds `[stat+0x3c8] = walk_slots` when the live word passes `wired`
  (a non-tag in-range pointer — a CELL POINTER qualifies!) but fails
  `dt_slots_word0_plausible` (a cell pointer's word0 IS the descr static's
  immortal tag → "not plausible dt_slots" → RESEED). For stat k=16/k=17
  that store lands IN THE CELLS. `probe_store_u64` succeeded (mapped
  writable __DATA). The R15 forbidden-zone rule (never store descr+0x3c8
  inside band∪cells) was implemented in the OTHER arms but MISSING here.

### 2d. THE FIX (landed on fix/t5-r80, not committed anywhere else)

The cell-clobber guard in the R76 seventh-face mirror arm: skip every
store whose tail address lands inside cell_lo..band_hi (the R15 rule,
extended one level up). Live A/B:

| posture (fence-run, scrubbed env, mtime-verified binary) | before guard | after guard |
|---|---|---|
| R63+R76 (the minimal crashing pair) | RC=139 wrap+0x15c 3/3 | **RC=139 GONE** — advances to the `pc=0x50000c0000000` blr-through-tag in `get_initial_from_ufunc+0x1a4 ← PyArray_NewLegacyWrappingArrayMethod+0x2a0` (InitOperators' legacy wrapping — the KNOWN band the R22 repair arm owns; the guard exposed it by un-blocking set_typeinfo) |
| FULL all-faces-ON | RC=139 wrap+0x15c 3/3 | **RC=139 wrap+0x15c GONE (0/3)** — new deterministic stop: `pc=to_value_impl+0x134c far=0x4 x21=0x4` under `get_attr_impl → PyObject_GetOptionalAttr ← _try_convert_from_dtype_attr+0x24 ← _convert_from_any+0x3ec ← PyArray_DTypeOrDescrConverterRequired+0xac ← array_empty+0xd8` (numpy's `_sanity_check` empty() converter crossing: a descr token round-tripped through to_value whose handle word reads 0x4) — 3/3 |
| cell census | 2 suspect of 24 | **0 suspect of 24** |

## 3. A-POSTURE REWIRE CRASH ATTRIBUTION (R79's priced item 3)

**NOT CONFIRMED — the R79 "A alone RC=139 deep _add_newdocs" posture is
NOT reproducible on the R80 tip.** A alone (R59+R62+R63): RC=1, the clean
`x.dot(x)` heaptype-dot wall, 3/3 re-verified. A+R78+R77b+R79,
A+R65+R66ab+R78+R77b+R79, A+R69, A+R71: all RC=1 (dot wall or the
`<foreign>` dtype wall). The rewire is NOT a live crash author in any
A-posture probed this round; the only live crash author found is the R76
seventh-face cell clobber (fixed).

## 4. Face A/B ledger (every posture fenced, scrubbed, this round)

| posture | RC | outcome |
|---|---|---|
| default (no faces) | 1 | clean named wall `Cannot interpret 'numpy.float32'` — byte-identical to landed main |
| R63 alone | 1 | same float32 wall |
| R76 alone | 1 | same float32 wall |
| A alone (R59+R62+R63) | 1 | `heaptype has no attribute 'dot'` (3/3) |
| A+R78+R77b+R79 | 1 | dot wall |
| A+R65 / A+R66a / A+R66b / A+R66ab(+R65) | 1 | dot wall |
| A+R69 trio / +R71 | 1 | dot wall / `<foreign>` dtype wall |
| R63+R76 (pre-guard) | 139 | wrap+0x15c, x21=shell, cells k=1/k=16 clobbered |
| R63+R76+MIRROR_OFF | 139 | the InitOperators blr-through-tag (get_initial_from_ufunc) — the mirror face masks that band; not the crash author |
| R63+R76+RESCAN_OFF / +HANDOUT_OFF | 139 | wrap+0x15c unchanged (rescan/handout are innocent) |
| R63+R76 (post-guard) | 139 | NEW named stop: InitOperators blr-through-tag (`pc=0x50000c0000000`, fp: get_initial_from_ufunc+0x1a4 ← NewLegacyWrappingArrayMethod+0x2a0) |
| FULL (post-guard) | 139 | NEW named stop: to_value_impl+0x134c far=0x4 in the array_empty converter crossing (deterministic 3/3; the import now gets past set_typeinfo AND the whole InitOperators band into _sanity_check's empty()) |

## 5. Next wall, priced in bytes

`to_value_impl+0x134c` derefs x21=0x4 (far=0x4): the descr VALUE numpy's
converter holds round-trips through our to_value/get_attr face and reads
a handle word of 0x4 — the descr token mint for DType-class attributes
(the R48 descr_instance family) is answering a raw small-int where a
block handle belongs, on the FIRST `_sanity_check` empty() crossing.
Priced next round: (1) pin which Value the get_attr face returns for
`np.float32` under FULL posture (the descr-instance token vs the
class token); (2) the InitOperators blr-through-tag needs the R22/R77b
word0 repair re-asserted at a seam BEFORE NewLegacyWrappingArrayMethod
(the R77b PROTOBLOCK face runs at the identity-pack seam — too late for
this band under the post-guard posture).

## Honesty rule

- NUMPY-OK: NO. Gate flips: NONE (all faces remain env-gated default-OFF;
  the default posture is byte-identical to landed main — re-verified live).
- dtypes band 17==17: NOT RUN (import does not complete under faces-ON).
- Named-progress stop: the caller + writer named with exact bytes, the
  fix landed on the branch, the wrap+0x15c crash class ELIMINATED (0/3
  post-guard), and the next wall named to the instruction.

## Landing

- **Commit `eadeb42f` on `fix/t5-r80`** (3 files, +151; ALLOW_UNSAFE_COMMIT
  + `[unsafe-ok:]` tag; nothing pushed to main).
- Binary: `/Volumes/tmp/aptarget/t5r80/release/antipythony` (mtime 18:04,
  newer than the newest source edit; the guard fix IS in the probed binary).
- Default posture: clean named wall RC=1, 3/3 (post-guard binary).
- Band gates (SERIALIZED, this binary): numpyexec 11/0 (one batch flake
  re-run clean in isolation — the serialized-battery rule), strdtype 11/0,
  addtype 10/0, npband 10/0, r50 11/0, r53 11/0, r55 10/0, r56 12/0,
  r58 11/0, r59 11/0 → **108 passed / 0 failed**.
- `cargo fmt --all --check` clean. Stock `.so` sha256[:8] **700142ac**
  re-verified after all probing.

## Files (committed on fix/t5-r80)

- `crates/ap-ce/src/exports_dlopen.rs` — [r80] FPCHAIN walk in the fault
  handler; exec-slot census; the cell census at the early anchor.
- `crates/ap-ce/src/state.rs` — THE FIX: the cell-clobber guard in the
  R76 seventh-face mirror arm (skip any +0x3c8 store whose tail lands in
  the walk-band cell table).
- `crates/ap-run/src/importer.rs` — [r80] exec census in exec_found_inner.
- Probe: `.scratch/t5r80/probe_r80.py`.
