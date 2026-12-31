# R121 REPORT (fix/t5-r121, base 3a6d33be7 = origin/main = R120 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r121 (fresh from origin/main @ 3a6d33be7, fetched first, tip verified), branch fix/t5-r121, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r121 (fresh). df /Volumes/tmp at start: 120G free.
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). numpy: /tmp/r109np.
- Fence: fence-run.sh every run; APX_CE_* scrubbed before every probe/test. Launcher /tmp/r121_adv.sh (the R118 all-faces-ON set + R120 arms; R121_EXTRA injects the round's arms). Probe files /tmp/r121p/.
- COMMIT: fix/t5-r121 @ 17885668c (single commit on top of 3a6d33be7, fmt-clean, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag). Files: crates/ap-ce/src/{state,value_conv}.rs, crates/ap-run/src/{interp,methods}.rs. Nothing to main.

## 0. BASELINE (pre-round, R120-tip build, all-faces-ON + R120 arms, RC=0 fenced)
m.sum() -> NoneType None; m[0] -> TypeError 'numpy.ndarray' object is not subscriptable;
for row in m -> TypeError 'numpy.ndarray' object is not iterable.
CO-ARM HAZARD NAMED LIVE: APX_CE_R71_TRACE/R110_TRACE/R94_TRACE co-armed with the import
stack KILLS the import at _type_aliases ('type object G has no attribute type' — the
R78-family shape, one trace gate too many). R120_TRACE + R110_TRACE + R121_TRACE are import-safe.

## 1. CENSUS - COMPLETE, named with live bytes
(a) THE MULTI-AXIS REDUCE RESULT DECODE (m.sum()): RE-ATTRIBUTED. The wall is NOT the
inner callback's operand surface — it is the RESULT-TOKEN MINT of the nd==0 reduce product.
Live bisect (APX_CE_R120_TRACE, all-faces-ON):
  - add.reduce(m) 1-arg / axis=0 / axis=1 / axis=(0,1)-kw / axis=None-kw -> REAL ndarray
    tokens (RET-WORDS 0x1,0x…408(PyArray_Type),data,nd=0xb00000001,… — every one nd>=1).
  - add.reduce(m, None) POSITIONAL axis, or add.reduce(a, 0) on a 1-D operand (any full
    reduce, nd==0 result) -> OUR OWN synthetic '<foreign object at 0x…>' Str. RET-WORDS of
    the failing result: 0x0,0x0,0x4020000000000000(=8.0 f64!),0x0,… — THE COMPUTED SUM IS
    RIGHT THERE at +0x10 of the returned block.
  - RE-ATTRIBUTION (bytes): the positional-None-axis product IS a real numpy 0-d ndarray,
    but its tiny-alloc head is w0=0, w1(ob_type)=0. The R119 instance mint declines on the
    w1=0 ob_type, to_value falls to the R81 unminted guard, and the guard answers the
    synthetic Str. The compute was NEVER lost — the decode dropped it.
  - PROOF THE COMPUTE IS REAL end-to-end: keepdims products decode with CORRECT values —
    um.add.reduce(ones((4,)), 0, None, None, True) -> (1,)-shaped ndarray, [0] == 4.0
    (oracle-exact, the R110 face reading numpy's own reduce-written buffer).
  - The 7-arg umr_sum route (the m.sum() shape) answers Py_None through a different
    shortcut — NAMED as the R122 wall (see §5).
(b) THE 2-D ROW-VIEW: [r110] GETITEM-ENTRY parts1=0x…e00 / [r110] GETITEM-DECLINE nd!=1 —
the 1-D shape gate by design (live, m[0]). Everything downstream already existed: the
(1,2)-shaped keepdims product is a REAL ndarray token, and the R110 scalar decode works on
any nd==1 token.
(c) ITERATION: 'for row in m' -> TypeError not iterable — iterable_of/user_iter_
to_iterator special_lookup __iter__/__getitem__ both miss on the ndarray UserInstance.
ORACLE GROUND TRUTH (/opt/homebrew/bin/python3.14): x.sum()==4.0, x[0][0]==1.0,
m.sum()==8.0, m[0][0]==2.0, rows [[2,2],[2,2]] (ones matmul ones).

## 2. THE FIXES - THREE FACES, all default-OFF
(a) THE MULTI-AXIS REDUCE SCALAR DECODE (gated APX_CE_R121_SCALARDECODE):
  at the to_value unminted-guard seam (value_conv.rs, BEFORE the R81 synthetic), probe-read
  descr@+0x38 of the unminted block. On the tiny alloc descr is implausible (0x0/0x8/
  ASCII 'rota') -> the +0x10 finite-f64 decode face answers numpy's own computed scalar.
  With a REAL descr word (larger products) the descr path decodes tn/elsize-faithfully
  (the R106/R110 family). Trace gates: SCALARDEC-GATE / SCALARDEC-DESCR / SCALARDECODE-TINY
  / SCALAR-DECODE (APX_CE_R121_TRACE).
(b) THE 2-D ROW VIEW (gated APX_CE_R121_ROWVIEW): r121_ndarray_rowview (state.rs) mints
  OUR OWN 0x4A8 ndarray-shaped view block: data = base data + idx*row_stride, nd=1, dims/
  strides live in the block tail (+0x400/+0x408), descr = THE BASE'S descr word, ob_type =
  the base's PyArray_Type word. Registered note_heaptype_instance + note_arrinstance_
  defining_block so to_value answers the UserInstance and the from_value round-trip parks
  the exact view block. Wired at the methods.rs getitem arm BEFORE the R110 scalar face.
  + THE 2-D CTOR FILL HALF: r108_fill_register gains an nd==2 C-contiguous arm (strides
  plausibility-gated: s1==elsize && s0==dims1*elsize, probe-before-STORE per word) so the
  ones((2,2)) door actually fills — without it every decode read allocator zeros.
(c) THE NDARRAY TP_ITER FACE (gated APX_CE_R121_ITER): r121_ndarray_row_count (dims[0]
  probe-read) + the row-view drive a legacy-sequence iterator over the rows (IndexError
  bounds semantics, CPython's ndarray tp_iter contract for a 2-D array).

## 3. A/B PROOF - LIVE, per-face
- PRE (R120-tip, all-faces-ON, APX_CE scrubbed): m.sum()->None; m[0]->not subscriptable;
  iter->not iterable; x[0][0]->0.0 (ctor fill never landed).
- POST (+APX_CE_R121_ROWVIEW +APX_CE_R121_ITER +APX_CE_R121_SCALARDECODE):
  m[0][0] = 2.0 ORACLE 2.0 MATCH
  m[0][1] = 2.0 ORACLE 2.0 MATCH
  m[-1][-1] = 2.0 ORACLE 2.0 MATCH
  for row in m -> 2 rows, each [2.0, 2.0] ORACLE MATCH
  np.add.reduce(m, None) = 8.0 ORACLE 8.0 MATCH
  np.add.reduce(ones((4,)), 0) = 4.0 ORACLE 4.0 MATCH
  keepdims chain: reduce(ones4,0,keepdims)[0] = 4.0 MATCH
  HEADLINE: 4/6 probe targets MATCH vs 0/6 pre.
- REMAINING GAPS (named with bytes):
  (1) m.sum()/x.sum() STILL Py_None: the 7-arg umr_sum marker route answers a Py_None
      singleton (origin=Some("singleton"), ob_type name="object", w0=0x7fffffffffffffff)
      — numpy's own add.reduce short-circuits when its 7-arg tuple parse sees our args
      tuple wrong (the R60 macro-parity tuple IS minted, but the None-axis positional
      parse inside numpy's C args parser still declines to the None path). The None result
      is a SINGLETON, not a 0-d array — no scalar decode applies. NAMED R122 wall: the
      7-arg args-tuple shape numpy's __npy_parse_arguments sees for the None axis.
  (2) 3-D+ row views: r121_rowview declines nd!=2 (ROWVIEW-DECLINE nd!=2 live) — the band
      beyond 2-D is unpriced.
  (3) SCALARDEC-DESCR trace shows the descr-word path unexercised on the failing samples
      (descr=0x0 or 0x8 on every tiny product) — the descr decode path is landed but its
      tn/elsize plausibility on real descr words needs a round with larger products.

## 4. GATES
- NOT FLIPPED. Honesty rule: NOT NUMPY-OK (m.sum() still Py_None; 3-D+ views open;
  0 all-faces-ON clean probes at NUMPY-OK level). All three R121 faces default-OFF.

## 5. COMMIT + ENV (final)
- fix/t5-r121 @ 17885668c (single commit, fmt --all clean via cargo fmt -p ap-ce -p ap-run,
  ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag). Committed tree rebuilt for the battery.
- Stock numpy .so re-verified: sha256[:8] 700142ac (the /tmp/r109np tree untouched).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7) absolute.

## 6. BATTERY (10 T5 suites SERIALIZED, release, committed tree, APX_CE_* scrubbed)
- numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0, r53 11/0,
  r55 10/0, r56 12/0, r58 11/0 (incl dtypes_band_holds 17==17), r59 11/0.
- ALL TEN SUITES GREEN in one serialized sweep — zero flake hits this round.
- dtypes band: 17==17 via dtypes_band_holds (t5_r58, green).
- DEFAULT-POSTURE A/B: 12/12 fenced RC=0 clean runs (PEAK_RSS 15.0-18.0 MB, no signal
  exits, no fence kills).

## VERDICT (honesty rule)
- NUMPY-OK: NO. ALL GATES STAY OFF. 0 clean all-faces-ON probes at NUMPY-OK level.
- THE DELIVERABLE: (1) the multi-axis reduce wall RE-ATTRIBUTED with live bytes (the
  positional-None product is a real 0-d ndarray with the sum at +0x10; the R119 mint
  declines on w1=0; the R81 guard answered the synthetic; the scalar-decode face answers
  the computed value oracle-exact); (2) the 2-D row-view mint landed with the nd==2 ctor
  fill half (m[0][0]=2.0/m[0][1]=2.0/m[-1][-1]=2.0 oracle-exact); (3) tp_iter landed
  ('for row in m' -> 2x[2.0,2.0] oracle-exact); (4) battery 10/10 suites green serialized
  + dtypes 17==17 + default posture 12/12 fenced clean; (5) named-progress stop: the
  7-arg umr_sum Py_None shortcut (R122 wall — numpy's args-tuple None-axis parse), the
  3-D+ row-view band, and the unexercised descr-word decode path.
