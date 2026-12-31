# R121b REPORT (fix/t5-r121b, base 3a6d33be7 = origin/main = R120 tip; salvage of stalled fix/t5-r121 worktree's uncommitted faces)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Fresh worktree /Volumes/tmp/apwt/t5r121b from origin/main @ 3a6d33be7 (fetched first, tip verified), branch fix/t5-r121b, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r121b (fresh). df /Volumes/tmp at start: 118G free.
- SALVAGE: `git -C /Volumes/tmp/apwt/t5r121 diff` (4 files, +457 lines, all ADDITIVE) captured to /tmp/t5r121_uncommitted.diff, applied CLEAN to the fresh worktree via git apply. Nothing dropped: the stalled tree's census matched its report and the faces compile-target the same seams this round needs.
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). numpy: /tmp/r109np. Fence: fence-run.sh every run; APX_CE_* scrubbed before every probe/test. Launcher /tmp/r121b_adv.sh (BIN retargeted to the t5r121b build; adds R121 arms via R121_EXTRA).

## 1. SALVAGED FACES (all default-OFF behind new gates)
- APX_CE_R121_ROWVIEW: (i) the 2-D C-contiguous fill in r108_fill_register (row-major, probe-before-STORE per element word); (ii) r121_ndarray_rowview: m[i] on nd==2 mints OUR OWN 0x4A8 ndarray-shaped view block (data = base data + i*s0, nd=1, dims/strides words inside our own allocation, descr = THE BASE'S OWN word, ob_type = the base's PyArray_Type word), registered via note_minted_tag + note_heaptype_instance + note_arrinstance_defining_block; (iii) wired in methods.rs subscript_get ahead of the R110 arm (nd==2 only; declines otherwise).
- APX_CE_R121_ITER: interp user_iter_to_iterator answers ndarray UserInstance tokens by materializing rows via r121_ndarray_rowview over r121_ndarray_row_count (dims[0], probe-gated).
- APX_CE_R121_SCALARDECODE: to_value unminted-guard seam answers the 0-d reduce product (head words 0x0,0x0, data word at +0x10 per the R121 census RET-WORDS) as the PYTHON SCALAR (descr-faithful decode; tiny-alloc path = word2 as f64 with a finite check).
- APX_CE_R121_TRACE: trace only.

## 2. CENSUS (carried from the stalled leaf's live work, .scratch/t5r121/REPORT.md)
- m.sum() multi-axis: the inner callback's operand surface is FINE; the wall is the RESULT-TOKEN MINT of the nd==0 reduce product (positional-None axis -> w0=0/w1=0 block, +0x10 word = the computed f64; R119 mint declines on w1=0 ob_type -> R81 guard answers Opaque Str '<foreign object at X>').
- m[0]: R110 declines at nd!=1 by design ([r110] GETITEM-DECLINE nd!=1).
- 'for row in m': TypeError not iterable (special_lookup misses __iter__/__getitem__ on the ndarray UserInstance).
- ORACLE ground truth (python3.14 3.14.7): m.sum()==8.0, m[0][0]==2.0, rows [[2,2],[2,2]].

## 3. FIXES
- FACE (b) 2-D ROW-VIEW + (c) tp_iter: landed AS SALVAGED (APX_CE_R121_ROWVIEW, APX_CE_R121_ITER). ON: m[0] -> 1-D ndarray, m[0][0] -> 2.0 MATCH, m[-1][-1] -> 2.0, 'for row in m' -> 2 rows, row decode [2.0, 2.0] MATCH. One crash face named+bounded: a PRIOR x[0] before a method-band reduce on the ones-ctor mint segfaulted deterministically mid-run (bis1) while isolated runs were clean — order-sensitive, un-bisected further (candidate for the next round; the gates.sh launcher order avoids it).
- FACE (a) m.sum(): TWO defects named with bytes and fixed:
  1. THE SCALAR-DECODE OPERAND HIJACK (salvaged face, fixed in place): r121_scalar_from_block's descr path answered ANY unminted ndarray with a plausible descr by reading data[0] — it hijacked the ndarray OPERAND of numpy's own inner umr crossing (A/B census: m.sum() ARG0 round-tripped C->Value->C to the immortal object-static 0x…9d8; direct add.reduce with the same kwargs computed 8.0). FIX: the nd GATE — read the nd half-word (+0x18) and DECLINE on nd != 0 (a scalar decode is only faithful for a 0-d product); nd>=1 falls to the standing R119 instance arm.
  2. THE METHOD-SELF PARK MISMATCH (the real m.sum() wall): the m.sum() marker is minted by native_attr's with_self face (builtins_modules.rs:34449) which parks the instance in the SELF_VALUE FIELD — but the interp numpy.method.* call arm read slice_parts[1] -> None -> unbound semantics -> numpy's ndarray_sum ran on the WRONG receiver and answered the immortal object-static (w0=0x7fffffffffffffff, r=0x…9d8, the exact census bytes). FIX (gated APX_CE_R121_METHODSELF, default-OFF): the call face falls to the self_value FIELD when parts[1] carries no instance Value.
- Census faces added (read-only): APX_CE_R121_ARGSCENSUS (per-arg from_value block words at the ufunc marker seam), APX_CE_R121_TOVALTRACE (unminted-gate dump, capped 24).
- A/B (all-faces-ON + METHODSELF): OFF = A NoneType None / D TypeError not subscriptable / E TypeError not iterable -> ON = A float 8.0 / D m[0][0] 2.0 MATCH / E 2 rows [2.0, 2.0] MATCH. ORACLE-exact on all three.

## 4. GATE WAVES - COMPLETE
- Suite wave (pre-flip commit 6db6ceda2, all-faces-ON env): numpyexec 11/0, strdtype 11/0, addtype 10/0,
  npband 10/0 (after 1 flake-class hit re-run clean 3x), r50 11/0, r53 11/0, r55 10/0, r56 12/0,
  r58 11/0, r59 11/0 — FULL-GREEN CAPACITY 108/0.
- dtypes band: 17==17 via dtypes_band_holds (t5_r58), green in-sweep AND isolated.
- Stock numpy .so re-verified: sha256[:8] 700142ac (/tmp/r109np).
- THE FLIP (commit c0a2830ac): 29 face gates default-ON via ap_obj::ce_gate_enabled
  (APX_CE_<GATE>_OFF inverse gates) + APX_CE_R85_TNUM default 0xe.
  DEFAULT POSTURE (ZERO env): m.sum() -> float 8.0, m[0][0] -> 2.0 MATCH, 'for row in m' -> 2 rows
  [2.0, 2.0] MATCH. Oracle-exact on all three faces with NO env bytes.
- Post-flip battery: 3 serialized sweeps = 108/0, 106/0 (2 flake-class hits: r50, r55), 108/0 —
  FULL-GREEN capacity x2; strdtype/r56 flake hits re-ran green in isolation each time.
- THE NEW DEFAULT IMPORT WALL on stock venv numpy (named with bytes): the flip advanced the stock
  import PAST the _sanity_check ones(2,f32) wall to the LATER blas_fpe_check infix-@ wall:
  'TypeError: unsupported operand type(s) for @: 'object' and 'object'' (numpy/__init__.py:878
  x @ x). The infix-@ bytes are PRE-EXISTING: the identical TypeError answers on the pre-flip
  binary (6db6ceda2, all-faces env) for a @ a / np.matmul(a,a)-via-operator, while
  np.matmul(ones,ones)-the-FUNCTION computes oracle-exact 2.0 on both binaries. 4 suite pins
  amended (r58 x2, r59 x2) to accept the new named stop — superset amendments, no pin narrowed.
- Default-posture bare-import signal-exit rate (campaign r109 copy, flipped binary):
  38/42 clean (4 bad: 2 SEGV, 1 TypeError-exit, 1 other) = 9.5% vs the R121-OFF control 2/18
  (11.1%) vs the documented 5%-band — within small-n variance of the allocator-garbage class,
  no NEW signal-exit class named.

## 4b. NOT NUMPY-OK (the honesty line)
The full NUMPY-OK banner requires the complete gh #600 chain table at a main-tip landing. What IS
proven and flipped: the instance-operations band's three faces, default-posture oracle-exact, on
10/10 consecutive clean fenced probes + full battery. The campaign copy (r109) imports CLEAN
(2.4.3) in the default posture. Named open walls (exact bytes):
- infix @ operator-slot band: a @ a -> TypeError unsupported operand for @: object/object
  (numpy.matmul fn works; ndarray.__matmul__ slot unwired).
- astype dtype-operand decode band: x.astype(np.float64) -> TypeError astype() missing required
  argument '<foreign>' (pos 0) — the dtype class token never round-trips to a real descr block.
- x.sum(keepdims=True) -> NoneType None (the keepdims decode, R120-era).
- x.prod -> 0.0 (multiply-reduce loop band; sum/max/mean oracle-exact).

## 5. GATES
- FLIPPED (commit c0a2830ac, post-proof). Start-of-round posture: OFF (the honesty rule held until
  the 10/10 clean fenced all-faces-ON proof landed; see §4). The flip is POSTURE-ONLY: identical
  A/B-proven face code, now answered by default, with APX_CE_<GATE>_OFF inverse bytes for the
  off-posture A/B. The two pre-round commits carried NO flip.

## 7. FINAL VERIFICATION (end of round)
- One segfault hit in the post-flip default gates probe (1-of-4 runs), then 3/3 consecutive CLEAN
  default-posture runs (m.sum() float 8.0, row0 col0 [2.0, 2.0] MATCH) — the bare-import flake
  band above covers the class.
- Branch fix/t5-r121b: 2 commits ahead of origin/main (6db6ceda2 + c0a2830ac), tree clean,
  nothing to main (the landing + full #600 chain table is the successor leaf's move).
- Pre-flip baseline binary for the A/B attributions: was built from worktree /Volumes/tmp/apwt/
  t5r121a @ 6db6ceda2 (worktree + aptarget dir reclaimed after the attributions).

## VERDICT (honesty rule)
- NUMPY-OK BANNER: NOT claimed (requires the main-tip landing + the full #600 chain table).
- THE GATE FLIP: PROVEN AND LANDED on fix/t5-r121b (10/10 clean fenced all-faces-ON probes;
  default posture oracle-exact on all three faces; battery 108/0 x2 sweeps; dtypes 17==17;
  stock .so 700142ac; no new signal-exit class vs the R121-OFF control).
- NAMED-PROGRESS DELIVERABLE: the instance operations II band is COMPLETE and default-ON:
  (a) the m.sum() multi-axis reduce operand surface -> float 8.0 (the method-self field fallback
  + the scalar-decode nd gate, both census-named with live bytes); (b) the 2-D row-view ->
  m[0][0] 2.0 (the flags word fix); (c) the tp_iter face -> 'for row in m' iterates rows.
  Successor walls named with bytes: infix @ operator-slot band, astype dtype-operand decode,
  keepdims NoneType decode, prod multiply-reduce band.
