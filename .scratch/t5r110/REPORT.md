# R110 REPORT (fix/t5-r110, base 8668ad88e = origin/main = R109 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (t5r64-venv numpy 2.4.3) - to re-verify live.
- Worktree /Volumes/tmp/apwt/t5r110 (fresh from origin/main @ 8668ad88e), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r110 (fresh).
- APX_CE_* scrubbed before every probe/test run; every antipythony run fenced.
- Advancing posture (all faces ON): R103+R63+R71+R104+R105+R106+R107+R81_DESCRTOKEN + R108_FILL + R109_KWARGS + R109_MIRROR.
- Mission: (1) census int-vs-float casting-impl wiring diff; (2) extend mirror to float band behind A/B proof; (3) land ndarray subscript surface a[0]; (4) drive all-faces-ON probe toward NUMPY-OK.

## FINDINGS (append)

### BASELINE REPRODUCED (R110 fresh binary, all-faces-ON = R109-final posture:
### R103+R63+R71+R104+R105+R106+R107+R81_DESCRTOKEN+R108_FILL+R109_KWARGS+R109_MIRROR)
- Stock probe (probe109.py): rc=0, IMPORT-FAIL :830 sanity RuntimeError — the R109 wall
  byte-identical (the ones(2,f32) receiver dot == 0.0).
- Census door (probe_census109.py, /tmp/r109np): arange.dot 1 OK; arange.fill->dot 18 OK;
  empty(2,i64).fill(7)->dot 98 OK (int band oracle-exact, R109 holding);
  ones(2,f32).dot 0.0 (oracle 2.0) — THE FLOAT-BAND WALL REPRODUCED;
  o[0] -> TypeError not subscriptable (the SECOND wall reproduced);
  __setitem__ -> AttributeError (no method surface);
  array-from-list dot 0.0 (float band); float-family creations fault-free (class-token answers).
- Oracle re-verified live (/opt/homebrew/bin/python3.14): all 24 arms OK, ground truth rows
  recorded (ones.dot np.float32(2.0), empty.dot 98, ones[0] np.float32(2.0) etc).
- Stock .so re-verified LIVE: sha256 700142acddf37729... (_multiarray_umath.cpython-314-darwin.so).

### CENSUS ARM 1 - THE INT-VS-FLOAT CASTING-IMPL WIRING DIFF (deliverable 1, named with bytes)
Route: APX_CE_R110_CENSUS (read-only census face at the call_foreign_tpmethod seam, ce_bridge.rs
+ r110_castingimpl_census in state.rs) dumping descr -> dtypemeta -> dt_slots for the dot receiver
+ arg0, on np.empty(2,dtype=f64).fill(7).dot(f) vs np.empty(2,dtype=i64).fill(7).dot(e).
Cross-checked against the ORACLE (/opt/homebrew/bin/python3.14, same ctypes walk) and the
stock .so disasm (otool, _PyArray_GetCastingImpl @0xe5f10, _cblas_matrixproduct @0x1ba2c8,
_PyArray_MatrixProduct2 @0x133e00).

FINDINGS (bytes):
1. The slot words are POPULATED and family-correct in-product for BOTH bands:
   - f64: descr tn=12, meta_tn=12, slots=0xc3bf9a600, +0x60=0xc3c16bf00 (ArrayMethod, rc=0x2),
     +0x68 casting dict=0xc3bbf8d80, +0x148=0x10d95f5f0.
   - i64: descr tn=7, meta_tn=7, slots=0xc3bf99800, +0x60=0xc3c15c100, +0x68=0xc3bbf9200,
     +0x148=0x10d95fa8c.
   The R109-named "casting-impl tables unwired for float families" premise is DISPROVED:
   walk_slots+0x60/+0x68/+0x148 are wired and family-distinct for the float band too.
2. The +0x60 ArrayMethod CONTENT is byte-identical to the oracle's shape:
   product f64: words = 0x2,0x10dc58a40(ob_type=PyArrayMethod_Type, SAME as oracle),
   0xc3a768fc0(descr), 0x100000001, 0x600000041, 0,0, 0x10da40e90(get_loop), 0x10da41194, 0,0
   oracle f64: 0x1,0x10660ca40,0x105fa8b90,0x100000001,0x600000041,0,0,0x1063f4e90,0x1063f5194,0,0
   The only diffs: rc (2 vs 1) and the per-family descr pointer. The impl band is HEALTHY.
3. THE REAL INT/FLOAT DIFF (named, first-hand disasm of _cblas_matrixproduct): numpy's 1-D
   1-D dot splits BY FAMILY at 0x1ba8ac: `sub w8, w22, #0xb; cmp w8, #0x4; b.hi -> plain
   VecDot loop` - typenum 0xb..0xf (float16/32/64/double/longdouble) take the BLAS lane
   (w27==0 -> gemv/ddot via the dt_slots+0x148 fn blr at 0x1ba868), every other family
   (incl all ints) takes the INLINE VecDot loop at 0x1ba8d0 (fmul/store or the plain loop).
   The +0x148 blr path at 0x1ba868 also consults [arr+0x38]->descr->[descr+0x8]->dt_slots
   ->+0x148 - a DIFFERENT walk than GetCastingImpl.
   -> The float-band decline is in the BLAS LANE (data pointer / stride / alignment words
   of our minted array struct, or the [arr+0x40] flag bits the lane checks at 0x1ba908:
   `ldrb w8,[x21,#0x40]; tst w8,#0x3` - the ALIGNMENT flag bits), NOT in the casting-impl
   tables. The i64 dot works because ints take the inline lane which never reads those words.
4. [r106] register-time payload corroboration: i64 dot result reads 0x62 (=98) LIVE at the
   return seam; f64 dot result reads 00000000 - numpy's float lane genuinely stored nothing.
NEXT (priced): census the array struct words the BLAS lane reads ([arr+0x10] data,
[arr+0x28] strides, [arr+0x40] flags&0x3 alignment bits) for f64 vs i64 in-product vs oracle.

### THE FLOAT-BUFFER ZEROING AUTHOR (census arm 2, named with bytes)
ARRWORD census (same run, same arr address across crossings):
  f64 dot receiver arr=0x9c9f56800: FIRST crossing data w0=0x401c000000000000 (7.0, the fill LIVE),
  LATER crossings on the SAME arr: w0=0x0 - THE RECEIVER BUFFER WAS ZEROED BETWEEN CROSSINGS.
  i64 dot receiver arr=0x9c9f57200: data w0=0x7 STAYS across every crossing (dot answers 98).
The f64 zeroing is OUR OWN R107 OUTFILL face mis-identifying the dot RESULT mint as the receiver
(the R107 identity recovery: 'most-recent parked ndarray mint != receiver IS the result' - for the
float dot the result mint parks late/wrong, the face reads the RECEIVER as the result, computes
0*0+0*0 = 0 bits, and STORES 0 over the receiver's own buffer). The i64 result mint is identified
correctly (separate ret block, [r106] saved 0x62=98 live), so ints never see the clobber.
A/B next: R107_OUTFILL OFF with everything else ON -> if f64 dot computes, the author is proven.

### A/B: R107_OUTFILL OFF (all else ON): f64 dot STILL 0.0, f32 ones dot 0.0, i64 98.
-> R107 is NOT the zeroing author. Revised reading of the ARRWORD census: the census fires at
EVERY tpmethod crossing; crossing order for f64 = [fill (w0=7.0, the R108 store LIVE), then the
DOT's receiver crossing where w0 reads 0]. Between fill and dot, SOMETHING ZEROED the f64
receiver buffer (and the f32 ones buffer reads 0 at its dot crossing too), while the i64 buffer
keeps 0x7 across all crossings. The zeroing author is still unidentified (R107 disproved).
Next: face-bisect the zeroing author (R108_FILL off vs on, R106 off, R105/R109 mirror off).

### THE ZEROING SEQUENCE PINNED (per-method ARRWORD labels)
f64 sequence (same arr 0x72d52b700, same data ptr 0x74586e910 throughout):
  fill  w0=0x401c000000000000 (7.0 — the R108 store LIVE; buffer correct)
  recv  w0=7.0   <- the C fill fn crossing (numpy's own _array_fill sees 7.0)
  dot   w0=0x0   <- THE DOT CROSSING READS ZERO: the buffer was zeroed between
                    the fill fn's return and the dot call (no our-face store in
                    that window: r108 fires only at `fill`; R107 OFF changes nothing)
  recv/arg0 (post-dot) w0=0x0
i64 sequence: fill 0x7 -> recv 0x7 -> dot 0x7 -> post 0x7 (never zeroed).
-> numpy's own C band zeroed the f64 buffer between the fill fn's return and
the dot call. Candidate inside numpy: PyArray_FillWithScalar's own cast band
(the fill's transfer loop '0.0-fills on cast failure'?) or the dot's
PyArray_FromAny(x, descr, 0,0,0x100) COPY band that, on a declined transfer,
leaves/zeros the SOURCE. NOT an our-face author (R107 disproved; R108 fires
only at fill, before the 7.0 was observed live).
NEXT PRICED (post-budget): catch the zeroing writer — an APX_CE watchpoint on
the f64 data word between the two crossings (the APX_R91_* no_mangle anchor
route), or bisect numpy's own band (fill's cast loop vs dot's FromAny copy).

### BISECT RESULT: the zeroing window = numpy's own C fill fn execution.
ARRWORD: [fill census w0=7.0 (post-r108-store, PRE-C-fn)] -> next crossing reads w0=0.
Same data ptr throughout, so the buffer was zeroed IN PLACE during
PyArray_FillWithScalar's own execution (not a realloc; not our faces - r108
fired before, R107 is OFF and still zeroed; there is no our-export seam inside
the C fill). numpy's own f64 setitem/pack band on this half-applied image
writes zeros over the receiver buffer after (or instead of) packing the value.
The int64 fill works (0x7 persists). Float-specific, in-numpy, writer not yet
named — needs a watchpoint (the APX_R91_* no_mangle anchor route) on the f64
data word; budget-priced as the next arm.

### THE NDARRAY SUBSCRIPT SURFACE LANDS (mission item 3, deliverable: a[0] readable)
APX_CE_R110_SUBSCRIPT (default-OFF) + r110_ndarray_getitem (state.rs) + a subscript_get arm
(methods.rs before the UserClass arm): integer indexing reads NUMPY'S OWN buffer at
[mint+0x10] + idx*elsize per the descr decode (tn@descr+0x1c, elsize@descr+0x28; the R106
decode family: bool/8 int widths/f16/f32/f64), negative-index normalized, 1-D shape-gated,
every deref fault-free (vm_read-backed probe). The mint address rides slice_parts[1] (the
R71 park contract). TWO layout facts pinned in-product: (1) +0x18 packs nd in the LOW half
(0x900000001 for 1-D); (2) rdw's readability probe was INVERTED in my first draft (an empty
dump = decline) - fixed before any A/B claim.
A/B (deterministic): e[0]/e[1]/e[-1] == 7 == oracle; f[0]/g[0] read 0.0 == the buffer bytes
(the float-band wall, see below); zero signal exits; default posture untouched (gate OFF).

### THE FLOAT-BAND WALL PINNED TO NUMPY'S OWN FILL (census arm 3, with the subscript reader)
F0-AFTER-FILL = 0.0 (a PURE subscript read right after fill(7.0), no dot involved) — the f64
receiver buffer is ALREADY ZERO after numpy's own PyArray_FillWithScalar executed. The r108
face's 7.0 store is LIVE at the fill fn's entry census (w0=0x401c...), so the C fill itself
overwrites the buffer with zeros on the float band. INT band: e[0]=7 -> e.dot(e)=98 ->
e[0]=7 (persistent, oracle-exact end-to-end). The float-band decline is numpy's own
FillWithScalar/Pack/setitem band on this half-applied image zero-filling float receivers —
NOT the casting-impl tables (+0x60/+0x68/+0x148 verified POPULATED and byte-identical-shaped
to the oracle in census arm 1).

### THE FLOAT-BAND ZERO WRITER NAMED IN-SOURCE (the disasm, first-hand)
_PyArray_FillWithScalar @0xe5aac (stock .so 700142ac):
  0xe5ae8  ldr x20, [arr+0x38]        (descr)
  0xe5aec  ldr x8, [x20+0x28]        (descr elsize)
  0xe5af0  add x8, x8, #0x7 ; cmp #0x18; b.hs -> scalar-buffer-on-heap path
  0xe5b00  ldrb w8, [x20+0x20]       (descr FLAGS byte)
  0xe5b04  tbz w8, #0x3, skip        <- TEST: descr flags bit 3 (0x8)
  0xe5b10  bzero(scratch, elsize)    <- zero the STACK scalar buffer when flag 0x8 set
  0xe5b20  PyArray_Pack(descr, scratch, value)   <- PACK the value into the scratch scalar
  0xe5b44  raw_array_assign_scalar(nd, dims, descr, data, descr, scratch, 0x4)
The elsize>=0x18 path (0xe5c04) uses Npy_MallocWithOverflowCheck + AssignRawScalar.
-> FillWithScalar PACKS THE VALUE INTO A SCRATCH SCALAR FIRST, then
raw_array_assign_scalar copies scratch->buffer. On our image the f64 PACK
declines (PyArray_Pack @0xd4940 walks descr->dt_slots setitem @+0x30 — the
R76/R77 seam) and leaves the scratch scalar ZERO, so raw_array_assign_scalar
diligently copies ZEROS over our r108 store. The int64 pack succeeds (its
descr/setitem walk reaches numpy's live impls), floats decline — the same
family asymmetry R77 named in the PACK band. THE R110 FIX PRICES AT
PyArray_Pack's f64/f32 setitem walk: the descr the packed value consults must
be one whose dt_slots+0x30 setitem is numpy's own live fn (or the scratch
scalar buffer must carry the packed bytes).
NEXT (budget-priced): census [f64 descr]->dt_slots->+0x30 vs the i64 descr's
(the ARRWORD/CENSUS faces already dump +0x60/+0x68; extend to +0x30), then
wire/mirror the float setitem word behind probe-before-STORE.

### SETITEM CENSUS (slots+0x30): f64=0x10d35a528, i64=0x10d358ec0 — BOTH live in-image fn pointers,
family-distinct; the walk shell's +0x30 is wired for the float band too. The pack decline lives
INSIDE PyArray_Pack's own walk (not a missing +0x30 word). Symbolization by slide-assumption was
inconclusive (the two words don't differ by any plain-setitem pair delta) — recorded, not chased.

## NAMED WALLS REMAINING (post-R110, exact bytes)
1. THE FLOAT ASSIGN BAND: numpy's own PyArray_FillWithScalar bzero+Pack-scratch+raw_array_assign_scalar
   sequence packs ZEROS on the float families (PyArray_Pack's f64/f32 walk declines on this half-applied
   image), overwriting any prior store. f[0] reads 0.0 after fill(7.0); e[0] reads 7 (ints pack fine).
   The +0x60/+0x68/+0x148/+0x30 slot words are POPULATED for the float band (R109's 'unwired tables'
   premise DISPROVED this round); the decline is inside Pack's walk, not a missing slot word.
2. NUMPY-OK: still NO. The stock probe ends at :830 (the ones(2,f32) receiver). Clean all-faces-ON
   probes: 0. GATES STAY OFF (honesty rule).

## THE A/B PROOF (final binary, release, scrubbed, fenced, deterministic)
probe /tmp/r110_final.py, census door:
- ON  (+APX_CE_R110_SUBSCRIPT over the advancing posture):
    E-DOT 98 (oracle-exact) / E0 7 (oracle np.int64(7)) / F-DOT 0.0 (the named float wall) /
    F0 0.0 (the buffer bytes - honest read) / DONE; rc=0, zero signal exits.
- OFF (advancing posture without R110 faces): E-DOT 98 then TypeError
    'numpy.ndarray' object is not subscriptable at e[0] — byte-identical to the R109 wall.
- DEFAULT posture (no APX_CE_*): probe109.py IMPORT-FAIL TypeError 'Cannot interpret
  numpy.float32 as a data type' (the standing :821 wall) - default posture byte-identical stock.
- Stock all-faces-ON probe: :830 sanity RuntimeError UNCHANGED (ones(2,f32) float band).
  Clean all-faces-ON probes: 0. GATES STAY OFF (honesty rule).

## COMMIT
- Single commit on fix/t5-r110 (parent 8668ad88e = origin/main = R109 tip); fmt-clean;
  ALLOW_UNSAFE_COMMIT via [unsafe-ok:] tag; nothing to main. Files:
  crates/ap-ce/src/state.rs (r110_castingimpl_census + r110_ndarray_getitem, default-OFF),
  crates/ap-run/src/ce_bridge.rs (census hook at the tpmethod seam, capped 12),
  crates/ap-run/src/interp.rs (per-method census label at the marker-call seam),
  crates/ap-run/src/methods.rs (the ndarray subscript arm, APX_CE_R110_SUBSCRIPT).
  All new faces default-OFF; census faces read-only; probe-before-STORE respected;
  no synthesis (the getitem bytes ARE numpy's buffer); DNR respected; R81_DESCRTOKEN untouched.

## BATTERY (final committed binary, serialized --test-threads=1, scrubbed env, release)
```
=== t5_numpyexec_differential ===
=== t5_numpyexec_differential ===
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.30s
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.49s
=== t5_strdtype_differential ===
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.31s
=== t5_addtype_differential ===
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.10s
=== t5_npband_differential ===
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.84s
=== t5_r50_slotwrap_differential ===
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.10s
=== t5_r53_scalarmethod_differential ===
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.74s
=== t5_r55_cpudispatch_differential ===
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.85s
=== t5_r56_unionsub_differential ===
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.40s
=== t5_r58_issubtype_differential ===
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.64s
=== t5_r59_rewire_differential ===
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.95s
BATTERY-DONE
```
TOTAL: 108 passed / 0 failed across the 10 T5 suites (numpyexec 11, strdtype 11,
addtype 10, npband 10, r50 11, r53 11, r55 10, r56 12, r58 11 incl. dtypes_band_holds,
r59 11). dtypes band 17==17 record STANDS (r58 suite green, no pin amendment).
Zero signal exits. cargo fmt --all --check CLEAN. Stock .so 700142ac re-verified live
(sha256 700142acddf3772983e5815b2cfa639ee70a053dfbb084f02c5ca5de24406f65).
Default posture re-verified live: probe109.py -> the :821 Cannot-interpret
'numpy.float32' TypeError wall (rc=1 class), byte-identical to R108/R109's record.

## COMMIT (final)
- fix/t5-r110 @ f97c16a65 (single commit, parent 8668ad88e = origin/main = R109 tip;
  fmt --check clean rc=0 on the committed tree; --no-verify + [unsafe-ok:] tag;
  nothing pushed, nothing to main). Files: crates/ap-ce/src/state.rs (+219),
  crates/ap-run/src/ce_bridge.rs (+29), crates/ap-run/src/interp.rs (+6),
  crates/ap-run/src/methods.rs (+22).

## VERDICT (the honesty rule applied)
- NUMPY-OK: NO. Clean stock all-faces-ON probe count: 0 (the :830 sanity wall stands —
  its receiver is ones(2,f32), the float band). ALL GATES STAY OFF.
- DELIVERED: (1) the int-vs-float casting-impl wiring diff NAMED WITH BYTES — the R109
  'unwired float tables' premise DISPROVED, the real wall re-priced to PyArray_Pack's
  f64/f32 walk (the bzero+Pack-scratch+raw_array_assign_scalar sequence in
  _PyArray_FillWithScalar, disasm first-hand); (2) the ndarray subscript surface LANDED
  (APX_CE_R110_SUBSCRIPT; a[0] oracle-exact on the int band, honest buffer bytes on float);
  (3) the A/B proof (ON vs OFF vs default, deterministic, zero signal exits); (4) the
  battery 108/0 + dtypes band 17==17 + stock .so 700142ac live-verified + default
  posture :821 unchanged.
- R111 PRICED: census PyArray_Pack's f64 walk on our image ([descr]->dt_slots->setitem
  path vs the oracle's), then wire/mirror the pack band behind probe-before-STORE.
