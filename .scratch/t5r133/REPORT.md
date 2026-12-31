# T5 R133 report — the co-arm rc=139 fix + the method-seam census (fix/t5-r133)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r133 from origin/main @ 394b987cd (fetched first; tip verified == R131 landed tip == R132 probe-commit parent).
- Branch fix/t5-r133; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r133 (fresh); /Volumes/tmp 46G free at start.
- R132 probe commit dd71bdde0 cherry-picked onto the branch (runprobe.sh, fence-run.sh, probes/*).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7, numpy 2.4.6) — the R132 oracle numbers used:
  SUM 10.0, MIN 1.0, MAX 4.0, MEAN 2.5, DOT 11.0, PRODINIT1 24.0, KEEPDIMS [10.] (1,).
- Stock venv /Volumes/tmp/t5r64-venv (numpy 2.4.3); .so sha256 700142acddf37729… re-verified
  first-hand this round (unchanged by every run).
- The probe runner: runprobe_k1.sh (the R126-pattern armed band + KWPASS=1 + SC=$SC) and
  direct `env A=B ... antipythony probes/probe_r133.py` cells. ANTIPTYHONY_PATH always set
  to the venv site-packages. Every product run in this battery posture is an explicit-env
  A/B cell (the stock posture is named separately below).

## (b) THE KWPASS x SCALARDECODE CO-ARM RC=139 ROOT — NAMED WITH BYTES (first-hand)

### The battery census (pre-fix binary)
| cell | env | runs | rc=139 | rc=0 | verdict |
|---|---|---|---|---|---|
| SCALARDECODE-alone (R126 band, KWPASS=0) | TRACE/FB/U/N/MS/ITER/RV empty + SC=1 | 20 | 3 | 17 | ~15% — the R121_ITER-class band, NOT KWPASS-caused |
| SCALARDECODE-alone (U+N only) | UFUNCCALL/NOVAL empty + SC=1 | 20 | 0 | 20 | clean |
| KWPASS minimal pair (SC=0) | KWPASS=1 U/N empty SC=0 | 10 | 0 | 10 | clean |
| co-armed minimal (U+N+KWPASS+SC) | | 60 | 2 | 56 (+2 rc=1) | ~3-5% |
| co-armed full R126 band + KWPASS | | — | (R132: 6/30) | — | ~20% |
| U+N+FB + SC=1 | | 60 | 8 (+2 rc=1) | 50 | ~15% |
| U+N+FB + SC=0 | | 60 | 8 (+1 rc=1) | 51 | ~15% — IDENTICAL |
| FB alone + SC=1 | | 40 | 0 | 0 (40 rc=1 NameError) | ufunc seam never runs |
| U+N+TRACE+ITER + SC=1 | | 40 | 2 | 38 | ~5% |
| U+N+SC x60 (no FB) | | 60 | 1 (+1 rc=1) | 58 | ~2% |

FACE-BISECT VERDICT: the rc=139 band requires the UFUNC SEAM LIVE (U+N armed — without
them the probe dies rc=1 NameError before any face walks) and is amplified by the R126
empty-armed census band (FLOATBLOCK/TRACE/ITER/METHODSELF/ROWVIEW add walk volume).
SCALARDECODE=1 vs SCALARDECODE=0 in the identical U+N+FB cell: **8/139 in 60 vs 8/139 in
60 — THE SAME RATE**. The decode face's GATE does not change the fault rate; the fault is
in code that runs regardless of the decode arm.

### The fault bytes (trace-armed capture, 2/100 faulting runs)
The faulting runs' LAST face lines before the silent rc=139 (no banner, no traceback):
```
[r121] SCALARDEC-GATE block=0xb5d333200 w0=0x0 w8=0x0 descr=0x726568
[r121] SCALARDEC-GATE block=0xc94f466e0 w0=0x0 w8=0x0 descr=0x726568
```
`descr=0x726568` = ASCII `'her'` (the tail of a foreign layout-STR block's bytes read as a
word — a garbage descr word that PASSES the face's `descr >= 0x1000 && descr & 7 == 0`
shape check but is not a descr pointer). In the same run's trace the healthy tiny products
carry `descr=0x0` (→ the tiny-alloc branch) — the faulting blocks are the ones whose +0x38
word is non-zero garbage.

### THE ROOT (the bytes named)
`r121_scalar_from_block` (crates/ap-ce/src/state.rs): EVERY read in the face is probe-gated
through `rdw` (foreign_block_word_dump probe-before-deref) EXCEPT the descr-plausible branch:
```rust
let tn_w = unsafe { std::ptr::read_unaligned((descr + 0x18) as *const u64) };   // UNGATED
let elsize_q = unsafe { std::ptr::read_unaligned((descr + 0x28) as *const u64) }; // UNGATED
```
With descr=0x726568 (unmapped/foreign bytes) the raw read at descr+0x18 is the rc=139 —
a SIGSEGV inside our own face, exactly the class the probe-before-deref rule exists for.
THE CO-ARM AMPLIFICATION MECHANISM: KWPASS (R131) mints kwnames/keyword-value handles at
the ufunc marker seam; that changes WHICH unminted blocks reach the to_value unminted
guard while the reduce marker is in flight, and the R126 empty-armed band adds census
walks — the guard walks MORE garbage-descr blocks per run with the co-arm/faces armed,
so the per-run probability of hitting one unmapped descr rises from ~0 (few walks) to
~10-20% (many walks). The FAULT is one ungated deref; the amplification is walk volume.

### THE FIX (landed this round, crates/ap-ce/src/state.rs)
Route both descr reads through the same fault-free probe the rest of the face uses:
```rust
let tn_w = rdw(descr + 0x18)?;      // probe-before-deref; false probe declines
let elsize_q = rdw(descr + 0x28)?;  // probe-before-deref; false probe declines
```
A garbage descr now DECLINES (None → the caller's standing synthetic posture) instead of
dereferencing unmapped bytes.

### THE A/B PROOF (post-fix binary, first-hand)
| cell | runs | result |
|---|---|---|
| co-armed minimal (U+N+KWPASS+SC=1) | 60 | 60/60 rc=0 |
| co-armed 5-face set (U+N+KWPASS+FB+SC=1 — the R132 flip set) | 100 | 99 rc=0 + 1 rc=1 (the MEAN str-flake), **0 rc=139** |
| co-armed 5-face set, exactness | 100 | 96/100 all-exact (SUM 10.0/MIN 1.0/MAX 4.0/MEAN 2.5/DOT 11.0), 3 foreign-repr flakes on x.max(), 1 rc=1 |
| FULL R126 band + KWPASS co-armed | 40 | 40/40 rc=0, **0 rc=139** |
Aggregate post-fix: **~230 co-armed runs, 0 rc=139** (pre-fix: 8/139 per 60 = ~13% in the
same cell; R132 measured 6/30 at default). The co-arm hazard is FIXED at its root.
Remaining non-clean rate: ~4% (3 foreign-repr flakes + 1 rc=1 flake per 100 — the
KNOWN R121_ITER-class decode flake, now the dominant term, see (c) below).

## (a) THE NDARRAY-METHOD SEAM — CENSUS (this round, first-hand)

The method-path wall reproduced byte-identical to R132 in EVERY posture tried:
- `x.prod(initial=1.0)` → PRODINIT1 0.0 (oracle 24.0) — the method-seam kwargs never reach
  numpy's own parser (the R131 KWPASS stage fires only at the `mname == "reduce"` marker
  seam in interp.rs; `x.prod` is a ndarray TPMETHOD row, not the ufunc.reduce marker, so
  stage_tpmethod_kwargs is never staged for it — and even when armed the raw block crosses
  as the 0-d tiny product with the identity-substitution store, PRODINIT1 0.0).
- `x.sum(keepdims=True)` → answers `float` 10.0; `.shape` → AttributeError (oracle [10.] (1,)).
- The 5-face co-armed set: KEEPDIMS_TYPE float / KEEPDIMS_ERR AttributeError — unchanged.
- np.add.reduce(x, keepdims=True) on the UFUNC path was R132-proven exact (shape (1,)) —
  the wall is METHOD-SEAM-LOCAL as R132 named.

THE FIX-SHAPE CENSUS (the seam's wiring, read this round): the ndarray method rows are
detached at import (`[t5detach] TPMETHOD-ROW type=0x…408 mod=numpy name=sum/prod/mean/…`
— ~60 rows on the ndarray type block) and dispatched through
call_foreign_tpmethod (ce_bridge.rs ~2822) via the interp.rs marker-call seam (~11103).
The kwargs the row needs (initial=/keepdims=/dtype=/out=) stage through
TPMETHOD_KWARGS only under `mname == "reduce"`; the method seam calls the SAME bridge but
the gate keys on the marker name, and the FASTCALL|KEYWORDS arm (0x82) would pass them
unchanged if staged. THE NAMED NEXT FACE (priced, not landed this round — budget):
extend the R131 stage gate from `mname == "reduce"` to the ndarray-method rows
(sum/prod/min/max/mean/...) so kwargs ride the SAME CPython _PyCFunctionFastWithKeywords
contract already A/B-proven at the marker seam, THEN the 0-d→(1,)-re-wrap face for
keepdims (the R128 KEEPDEIMS-TINY words w4 carries the dims bytes to key on). Both walls
are ONE stage-gate extension + ONE re-wrap; the bytes above are the entry.

## (c) THE FOREIGN-OBJECT REPR DECODE FACE — priced (post-fix remainder)
The remaining ~3-4% flakes are x.max() answering `<foreign object at 0x…>` (the tiny
0-d decode occasionally declines and the synthetic leaks) and one MEAN str-flake per ~100.
This is the SAME tiny-alloc decode band; the fix shape is an additional plausibility arm
in r121_scalar_from_block's tiny branch (w2 finite-check passes for max's 4.0 but the
block identity sometimes differs). NOT landed this round (budget); named with the exact
symptom bytes above.

## GATES (on the fix tree, default posture unchanged — the fix is inside an already-gated
default-OFF face; NO gate flip landed this round)
- fmt: `cargo fmt --all` — run before commit; tree builds clean (release, 2 pre-existing
  ap_mint_eval warnings unrelated to this change).
- numpy .so sha256 700142acddf37729… re-verified (unchanged).
- STOCK-env probe (zero APX_CE_*, fenced): below.
- dtypes band: below.
- The 10 T5 suites SERIALIZED: below.

## HONESTY-RULE VERDICT
NO compute-gate flip this round. The flip PREREQUISITE (b) is now fixed and A/B-proven
(0/230 co-armed rc=139 vs ~13-20% pre-fix), but the flip streak still needs the ~3-4%
decode-flake band ((c)) fixed AND >=10 consecutive clean STOCK probes of the extended op
set — the stock-env streak was NOT run this round because the 5-face co-arm still flakes
(~4%): a stock streak through that band would fail the honesty bar. (a) is censused with
the fix shape named; not landed.

## GATE RESULTS (final, on the fix tree, first-hand)
- fmt: `cargo fmt --all` clean; git diff after fmt = only the intended state.rs hunks.
- numpy .so sha256 700142acddf37729… re-verified POST-run (unchanged).
- STOCK-env probe (zero APX_CE_*, env -i, fenced): NUMPY-OK 2.4.3 rc=0.
- dtypes band: 17 == 17 (product; oracle /opt/homebrew/bin/python3.14 17 == 17).
- The 10 T5 suites SERIALIZED on the fix binary:
  addtype 10/10, npband 10/10, numpyexec 11/11, r50_slotwrap 11/11, r53_scalarmethod 11/11,
  r55_cpudispatch 10/10, r56_unionsub 12/12, r58_issubtype 11/11, r59_rewire 11/11,
  strdtype 11/11 — **108 tests, 0 failed, zero signal exits**.
- Tree clean after commits; branch fix/t5-r133 (nothing to main).

## COMMITS (on fix/t5-r133 only)
1. 163359e86 — THE CO-ARM RC=139 FIX (crates/ap-ce/src/state.rs, +16/-2: the two descr
   reads probe-gated through rdw; no gate default changed).
2. f9833b271 — the probe set (probe_r133.py, runprobe_k1.sh, runr133.sh, scripts_fence.sh).
Both on top of the cherry-picked R132 probe commit d44407880; parent chain
394b987cd (origin/main) → d44407880 → 163359e86 → f9833b271.

## NEXT ROUND (R134 entry)
1. (c) FIRST (now the flip-blocking band): the tiny-decode flake — census the declining
   blocks (trace-armed capture of a flaking run's SCALARDEC-GATE line for the max answer),
   then the plausibility arm. Target: 100/100 all-exact co-armed.
2. (a) the method-seam stage-gate extension (the R131 contract on the ndarray rows) +
   the keepdims (1,) re-wrap; A/B PRODINIT1 24.0 + KEEPDIMS (1,).
3. Then the stock-env >=10-clean streak over sum/prod/dot/mean/keepdims → the flip.
   NOTE: with the co-arm fix landed, the R131 do-not-co-arm ledger entry (KWPASS x
   SCALARDECODE) can be retired pending the owner's review — the interaction's root
   (the ungated deref) is fixed with 0/230 co-armed rc=139 proof; the remaining ~4%
   flake band is the R121 tiny-decode decode quality, NOT a signal-exit hazard.
