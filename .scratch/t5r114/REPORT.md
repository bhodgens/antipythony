# R114 REPORT (fix/t5-r114, base 5b063e4a9 = origin/main = R113 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so re-verified live: sha256[:8] 700142ac (/tmp/r109np numpy 2.4.3 _multiarray_umath).
- Worktree /Volumes/tmp/apwt/t5r114 (fresh from origin/main @ 5b063e4a9), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r114 (fresh).
- APX_CE_* scrubbed before every probe/test run; every antipythony run fenced (/tmp/fence-run.sh + /tmp/r114_adv.sh).
- Binary mtime verified vs source edits before every probe (one stale-binary round caught and re-built — see lessons).

## 1. THE RE-ENTRY CENSUS (mission item 1 — COMPLETE, named with bytes)

### A/B baseline reproduced (face OFF, /tmp/r114_base.out + /tmp/r114_def2.out)
np.matmul.2d TypeError 'object' object is not callable; np.dot.2d 'tuple'; x@x TypeError 'type'/'type'; arange-f64.dot 0.0 — all four R113 walls byte-identical on the R114 tree (gates OFF inert).

### THE RE-ENTRY FRAME NAMED (census face APX_CE_R114_RECEN, read-only, capped)
Landed: crates/ap-ce/src/state_r114census.rs (r114_reentry_census: fp-chain walk + dladdr per frame; full Backtrace at crossing 2) + the RECEN-ARM/OPDUMP/DESCRDUMP traces in the matmul arm (interp.rs, same gate).

Live census rows (all gated, all runs fenced):
- The recursion is deterministic: 1000+ UFUNCCALL-TPCALL rows with the SAME tok and a0==a1 (the same operand pair re-crossing), RecursionError at ~depth 1000.
- crossing=2 full backtrace: `runtime_pycall <- call_value_pub <- call_value <- eval_expr ...` — the re-entry is numpy's OWN gufunc machinery (inside the ufunc_call we blr) calling PyObject_Call ON THE MATMUL TOKEN AGAIN with the SAME two ndarray operands.
- THE CONVERSION DEFECT NAMED TO THE BYTE (OPDUMP/DESCRDUMP at crossing 2):
  - operand block a0=…d00: +0x38 descr = 0x…4e8 = base+0x2f4ed0+0x618 = the FLOAT64 band static (state.rs family table k=11 0x618 == float64/double).
  - the descr's OWN fields: kind/type bytes = 'f','d' (0x66/0x64), elsize/alignment = 8/8 — all float64-correct — but [descr+0x1c] type_num reads 0xc = 12 = NPY_FLOAT (off by one family).
  - numpy's matmul resolution reads PyArray_TYPE (= type_num=12), takes the float32 path against an elsize-8 float64 buffer, declines into the OBJECT loop, and the object loop calls the ufunc token again = the re-entry (the R95/R100 descr-mis-resolution class, now pinned to the exact word).
- The fp-chain walk named its limits: Rust release frames carry no frame pointers (f1:stop bigjump ~0x95_0000_0000); the C frames between runtime_pycall and numpy's ufunc internals are not fp-linked — the named-frame evidence for the C side is the runtime_pycall re-entry row (above); deeper C frames need a FAULTPC-class capture (not needed for the fix).

## 2. THE FIX AT THE CONVERSION SEAM (mission item 1 fix — landed, gated, A/B'd INSUFFICIENT-alone)

- APX_CE_R114_TNUMWIRE (default-OFF), crates/ap-ce/src/state.rs r114_operand_tnum_wire: at the matmul arm, BEFORE the ufunc_call blr, read each operand's descr (+0x38), read [descr+0x1c] type_num, derive the ABI type_num from the descr's OWN kind/type bytes (r114_descr_type_num_for — numpy's own registration identity, no synthesis), and store the correct value probe-before-STORE (apx_foreign_dest_writable) when the live word disagrees. A read-only static declines; an R63-writable-copy swivel path (descr pointer swap on the writable operand block) is wired behind the same probe discipline.
- A/B (deterministic, fenced, census door):
  - OFF: RecursionError, no wire line.
  - ON: `[r114] OPERAND-TNUM-WIRE descr=0x…4e8 0xc->0xd (kind 0x66 type 0x64)` — fires ONCE (first crossing; later crossings see tnum==want and return silently = the store persists), the word is 0xd for the rest of the run...
  - VERDICT: the wall DOES NOT FALL with the wire alone (np.matmul.2d still RecursionError with the tnum corrected). The type_num disagreement is REAL and now byte-named, but it is not the (only) re-entry author: with the descr reading double, numpy still re-calls the token — the next census target is the gufunc's loop-selection path AFTER a correct type_num (the cast/inner-loop band, likely the same declined-impl population R94/R92 named). HONEST: the wire is landed as a census-verified, gated, probe-before-STORE face whose intended effect (type_num mirror) is PROVEN live but whose wall-clearing is NOT proven.
- No gate flips: APX_CE_R113_UFUNCCALL stays OFF-default; APX_CE_R114_TNUMWIRE stays OFF-default; default posture byte-identical (re-verified live, /tmp/r114_def2.out: all four stock walls unchanged, zero signal exits).

## 3. np.dot 3-TUPLE RESULT CROSSING + AR-F ARANGE FILL (mission items 2+3 — NOT REACHED)
Budget went to the re-entry census + fix (the round's primary). Both walls re-verified UNCHANGED live this round (np.dot.2d 'tuple' with m[0][0] dying 'numpy.ndarray' object is not subscriptable; arange-f64.dot 0.0 vs oracle 1.0). Priced for R115: (a) the dot dispatcher-route result crossing at the IDISPATCH seam — the C-arg tuple shape returned as the ndarray; (b) arange f64 fill [descr+0x168 @0xf2d20] unchanged since R110.

## 4. PROBE / GATES (honesty rule)
- NUMPY-OK: NO. 0 clean all-faces-ON probes. ALL GATES STAY OFF (no flips — nothing to flip: this round landed census faces + one gated fix face that is proven insufficient-alone).
- Named-progress stop: the re-entry is named to the exact word ([float64 band descr +0x1c] = 0xc on the half-applied image), the wire face is landed + live-verified, and the remaining wall (gufunc loop selection after a correct type_num) is priced for R115.

## GATES / VERIFICATION (on the final committed tree)
- Battery: the 10 T5 suites SERIALIZED, scrubbed inside the runner = 108/0 (numpyexec 11, strdtype 11, addtype 10, npband 10, r50 11, r53 11, r55 10, r56 12, r58 11 incl dtypes band 17==17, r59 11); log /tmp/r114_battery.log. (A first battery run showed r53 1-fail — the documented leaked-APX_CE_* flake signature; the scrubbed serial re-run is green, and the single-suite scrubbed re-run confirmed 11/0.)
- Stock .so re-verified live: sha256[:8] 700142ac; oracle /opt/homebrew/bin/python3.14 (3.14.7).
- fmt --check clean; binary mtime vs newest source edit verified before every probe.
- All R114 stores probe-before-STORE/writability-probed; census faces read-only + capped; NO TypeRef synthesis; R49 short-__name__ untouched; R81_DESCRTOKEN untouched; do-not-reland ledger respected (no pre-seed, no answer patch at the binop site, no unwired answers — the wire mirrors numpy's own kind/type identity); BuiltinFn-kind markers: none minted this round.

## COMMIT
- fix/t5-r114, single commit on top of 5b063e4a9. Files: crates/ap-ce/src/state_r114census.rs (new: the census face), crates/ap-ce/src/lib.rs (mod decl), crates/ap-ce/src/state.rs (r114_operand_tnum_wire + r114_descr_type_num_for + trace caps), crates/ap-run/src/interp.rs (the census/wire call sites in the matmul arm).
- R115 PRICING: (1) re-census the gufunc path WITH the tnum wire ON — the loop-selection/cast band after a correct type_num (the R92/R94 declined-impl machinery is the first suspect; capture which declined impl the float64 matmul now picks); (2) the np.dot 3-tuple at the IDISPATCH seam; (3) AR-F arange fill.

## LESSONS (this round)
- STALE-BINARY ROUND-BURNER: two probe rounds ran against a binary that did not include the last interp.rs edit despite a "Finished" build line — the fence reported PEAK_RSS_KB=32 (a spawn crash, not the probe) and r114 lines were absent. Rule: after ANY edit, require the binary mtime > source mtime AND grep the binary with `strings` for a NEW unique marker string from the edit before trusting a negative-census result.
- env -i strips PATH → the fallback numpy tree loads and probes report alien walls; the default-posture check must scrub via the runner script, not env -i.
