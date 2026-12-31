# R126 report — EARLY + APPEND (fix/t5-r126, commit 63363c3ee)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r126 from origin/main @ 7668ec307 (fetched first; tip verified).
- Branch fix/t5-r126; commit 63363c3ee (fmt-clean, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag, nothing to main).
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r126 (fresh).
- Stock venv /Volumes/tmp/t5r64-venv numpy 2.4.3; _multiarray_umath.so sha256 700142ac… re-verified FIRST-HAND pre- and post-run.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7, numpy 2.4.6) — absolute.
- Fence: every product run went through runprobe.sh (env -u style scrub of APX_CE_* then per-run face assignment); A/B arming runs went DIRECT with faces inline.

## CENSUS (1) — IDENTITY RESOLUTION PER-UFUNC, FROM NUMPY'S OWN BYTES (named with bytes)
- `otool -tvV _ufunc_get_identity` on BOTH builds — stock-vendor 2.4.3 .so @0x1d2418 and
  oracle @0x1d2424 (identical shape):
  - `ldr w8,[x0,#0x1c]` — the identity i32 @+0x1c.
  - ctypes first-hand: the tag reads **-3 (PyUFunc_IdentityValue) on EVERY ufunc**
    (add, multiply, minimum, maximum — stock 2.4.3 and oracle 2.4.6). It is a TAG, not a value.
  - The getter's own switch: tag 0 → PyLong_FromLong(0); 1 → PyLong_FromLong(1);
    -1/-2 → Py_NoneStruct; **-3 → `ldr x0,[x0,#0xd0]`** — the identity_value PyObject* field
    @+0xd0 (with the 3.12+ immortal refcnt check `lsr w9,#30; cmp #2` before incref).
  - Field contents (ctypes id(ufunc)+0xd0, stock 2.4.3): add → immortal small int 0;
    multiply → immortal small int 1; minimum/maximum → the SHARED None singleton
    (same pointer 0x10112ea68 for both). Getter cross-check exact.
- WHY R125_UFUNCIDENT WAS NOT LOAD-BEARING (answered): the face correctly CALLED numpy's
  own tp_getset getter, but its answer crossed value_of_pub — a foreign-immortal block
  (PyLong_FromLong result / NoneStruct) re-minted through the plain CeObject route, so
  consumers never saw a Python Int/None. The call was right; the ANSWER DECODE was not.

## FIX (1) — R126_UFUNCIDENT2 (interp.rs `identity` attr arm, APX_CE_R126_UFUNCIDENT2, default-OFF)
- Parses the ufunc block address from the token name (the R120 identity source);
  probe-before-deref (foreign_block_word_dump); reads tag @+0x1c; mirrors the getter's
  own switch: 0→Int(0), 1→Int(1), 2→Int(-1), -1/-2→None, -3→read PyObject* @+0xd0.
- Decode of the identity_value block: IN-PRODUCT blocks (ob_type = the PyLong_Type layout
  cell — numpy's init created these through OUR runtime) decode through the registered
  `to_value` face (the same face every C consumer of these blocks rides — NO foreign
  value_of crossing). FOREIGN 3.14 small-int blocks decode by the ctypes-census layout:
  lv_tag @+0x10 (bit0 = unsigned-zero, bit1 = negative), digit0 @+0x18. Multi-digit
  declines (never guess).
- **A/B attr proof (product binary, compute env, OFF vs ON):**
  - OFF: add.identity 0 / mul.identity 0 / min.identity 0 (the hardcoded posture)
  - ON: **add 0 / mul 1 / min None — ORACLE-EXACT**

## CENSUS+PROOF (2) — THE PROD WALL ADVANCED (named one level deeper, not flipped)
- With UFUNCIDENT2 ON the identity attr is exact, yet **m.prod still answers 0.0**
  (A/B stable 3/3; sum/mean/max stay oracle-exact).
- The wall is INSIDE numpy's own reduce. Disassembly census (`_DOUBLE_setitem` @0x6528
  in the stock .so):
  - fast path: value ob_type == PyFloat cell (0x2fa6c8) → load ob_fval @+0x10;
  - slow path (our minted Int identity): `PyNumber_Float` — OUR export, and the
    PACKCENSUS trace shows **PF-EXIT res_null=false (the conversion SUCCEEDS)** via the
    R111 FLOATBLOCK re-mint;
  - yet the accumulator seed still lands 0.
- Behavior census (product binary): mul.reduce answers 0.0 for [3.0], [2,5], 2-D,
  ones, zeros; **even explicit initial=3.0 answers 0.0**; int-array mul.reduce answers
  **5e-323 = the raw bit pattern of 2** (the loop's writes never land); empty prod
  answers 0.0 where the oracle answers 1.0 (the identity seed). sum/add/min/max all
  oracle-exact. float(i) and i*1.0 work at the Python level.
- NAMED: the R108 pack-band class — the reduce's accumulator fill for float receivers
  zero-fills when the pack face declines, and the multiply loop then runs onto a zeroed
  accumulator. The exact interior decline (which walk of
  descr→meta→+0x3c8→setitem rejects the seed, and why the ints lane writes raw bits)
  is the R127 entry point. The transient `AttributeError: type object '1' has no
  attribute 'type'` was observed ONCE in the ON posture (1 of 4 runs) — recorded as an
  interaction to watch when the face goes load-bearing on more paths.

## CENSUS (3) — KEEPDIMS REPR BAND (named, not fixed)
- keepdims=True returns a REAL (1,1) ndarray block crossing to_value; the R121
  tiny-alloc route (descr @+0x38 implausible → word2 as f64) collapses it to
  Float 10.0 BEFORE the nd gate can see it (type(k) is float; .shape/.ndim/subscript
  all fail). The repr is therefore flat by construction — value-exact 10.0.
- FIX SHAPE priced: answer the R119-style ndarray instance token for the keepdims
  product (descr wire on the product block) + the ndarray repr face; the same face
  then serves the m[0][0] band.

## CENSUS (4) — ASTYPE RC=139 NAMED FIRST-HAND WITH BYTES
- Crash .ips decode (antipythony-2026-12-30-182436.ips, EXC_BAD_ACCESS
  KERN_INVALID_ADDRESS at 0x0):
  `array_astype(+236) → PyArray_AdaptDescriptorToArray(+180) →
   find_descriptor_from_array(+100) → _PyArray_CastDescrToDType(descr=NULL)`.
- The dtype ARG is NOT the NULL: SCALARCLASS trace-named int64 → descr singleton
  0xc576f2d00 (the R103 identity economy fires on the astype crossing).
- `find_descriptor_from_array` disasm (@0xd50ac): reads [x1,#0x3c0] (dtype flags),
  branches on [x22,#0x3b0] == 0x15 (VOID-class) → the VOID branch, else
  `_PyArray_CastDescrToDType([x20,#0x38])`. Same-dtype astype (float64→float64)
  crashes too — the descr singleton's legacy-flags tail (+0x3b0 band) routes the
  wrong branch on this image. FIX priced: wire the singleton descr's +0x3a8..+0x3c8
  tail words to numpy's own static descr words (probe-before-STORE, the R63/R116
  band) — R127.

## m[0][0] + R121_ITER interaction
- Unchanged from R121 (the named wall: the row-view + iter face interaction RC=139;
  ledger recorded). Not touched this round.

## GATES (binary 19:31, faces default-OFF, commit 63363c3ee)
- STOCK-ENV import (zero APX_CE_*): NUMPY-OK 2.4.3 RC=0.
- dtypes band: **17 == 17 oracle-exact, 3/3 stock runs** (probe dtband3.py).
- numpy .so 700142ac re-verified pre- and post-run.
- FULL #600 CHAIN, 10 suites SERIALIZED, stock default posture (fresh build of this branch):

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/11 |
| t5_strdtype_differential | 11/11 |
| t5_addtype_differential | 10/10 |
| t5_npband_differential | 10/10 |
| t5_r50_slotwrap_differential | 11/11 |
| t5_r53_scalarmethod_differential | 11/11 |
| t5_r55_cpudispatch_differential | 10/10 |
| t5_r56_unionsub_differential | 12/12 |
| t5_r58_issubtype_differential | 11/11 |
| t5_r59_rewire_differential | 11/11 |

ALL GREEN, 108 tests, zero failures.

## VERDICT (honesty rule applied)
NO gate flip. The extended compute set still has prod/m[0][0]/astype/keepdims-repr RED
— the >=10-clean stock bar is not met. The round's deliverable is the named-progress
stop: the identity resolution census named per-ufunc from numpy's own bytes (tag@0x1c +
identity_value@0xd0 + the getter's switch, both builds), the R125
not-load-bearing question ANSWERED (answer-decode, not call), and the R126_UFUNCIDENT2
face landing with the attr A/B oracle-exact; the prod wall advanced one level (the
accumulator-seed pack-band decline inside numpy's own reduce, named with the
_DOUBLE_setitem disasm bytes); the astype crash named first-hand from the .ips to the
exact faulting seam. R127 starts at the reduce-seed pack decline and the descr-singleton
legacy-flags tail (+0x3b0).

## FILES
- crates/ap-ce/src/state.rs — r126_ufunc_identity_value() (the per-ufunc identity
  decode; to_value face for minted blocks + foreign lv_tag decode; probe-before-deref).
- crates/ap-run/src/interp.rs — the identity attr arm restructured: R126_UFUNCIDENT2
  face FIRST (independent of the R125 getter gate), R125_UFUNCIDENT getter arm kept
  as the census posture, hardcoded-0 decline kept.
- .scratch/t5r126/REPORT.md — this file (+ probe1.py the per-op battery).
- /Volumes/tmp/apwt/t5r126/runprobe.sh — the fenced per-op runner (env scrub + faces).
