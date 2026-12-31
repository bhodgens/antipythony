# R112 REPORT (fix/t5-r112, base 13197e8d6 = origin/main = R111 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (t5r64-venv numpy 2.4.3) - to re-verify live.
- Worktree /Volumes/tmp/apwt/t5r112 (fresh from origin/main @ 13197e8d6), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r112 (75G free).
- APX_CE_* scrubbed before every probe/test run; every antipythony run fenced.
- Mission: (1) census the copyto transfer band (which GDTF/casting-impl path the scalar assign takes, which word it reads, why it declines vs the pack band); (2) census NPY_PROMOTION_STATE (where numpy reads _global_promotion_state, oracle-first-hand, minimal wire); (3) fix the copyto band behind A/B proof so ones() fills; (4) drive the all-faces-ON probe toward NUMPY-OK.

## FINDINGS (append)

### BASELINE (pending first build of 13197e8d6)

### BASELINE (fresh binary 13197e8d6, release, scrubbed, fenced)
- Stock door (r111np) + R110-final faces + R111 faces ON: :830 sanity RuntimeError stands (rc=1) - byte-identical to R111's record.
- Census door (r109np), R110-final posture (no R111 faces): E-DOT 98 / F-DOT 0.0 / G-DOT 0.0 / G0 0.0 / H-DOT 0.0 / AR-DOT 0.0; np.full(2,7.0) raises
  AttributeError "type object 'numpy.ndarray' has no attribute 'dtype'" at numeric.py:384 (`dtype = fill_value.dtype` - asarray(7.0) returns a token with no
  .dtype attr; the R111-round KeyError b'NPY_PROMOTION_STATE' did NOT reproduce on the fresh binary in any posture tried - it is a SECONDARY chain frame:
  numpy/_core/__init__.py:17 `envkey not in os.environ` fires a Mapping.__contains__ KeyError whose chained traceback PRINTS above the real AttributeError
  in some postures; os.environ.get itself works and answers 'weak' first-hand).
- ADVANCING posture (+R111_CELLNOTGENERIC +R111_FLOATBLOCK +R111_PACKMIRROR +R85_TNUM=0xe +R92_IMPLLOOP +R94_OBJGETITEM): F-DOT 98.0 (the R111 fill fix
  holds); everything below unchanged.

### THE COPYTO CENSUS - THE SEAM NAMED (this round's headline fact)
- np.ones(n, dtype=X) = np.empty (CROSSES our bridge: [ap-ce] module_fn _multiarray_umath.empty nargs=3) + multiarray.copyto(a, 1, casting='unsafe')
  (NEVER CROSSES). APX_CE_TRACE census: the ONLY module_fn crossings during ones() are set_typeDict/array/_set_madvise_hugepage/_reload_guard/empty/arange/
  asarray. copyto is MISSING from the crossing list.
- WHY: numpy/_core/multiarray.py:1085 wraps copyto as
  @array_function_from_c_func_and_dispatcher(_multiarray_umath.copyto) -> overrides.array_function_from_dispatcher ->
  _ArrayFunctionDispatcher (a C CLASS exported by _multiarray_umath). Calling multiarray.copyto(a,1,casting='unsafe') is a C-level tp_call of the
  _ArrayFunctionDispatcher instance, which invokes the C copyto implementation DIRECTLY (C-to-C) - it never re-enters our interpreter, so no
  call_ce_module_fn crossing, so the R108 copyto arm in ce_bridge.rs:3612 (which called r108_fill_register("copyto", ...)) is DEAD CODE
  (double-dead: r108_fill_register also declined mname!="fill" at state.rs:8315). THE R108-NAMED "copyto band" WAS NEVER REACHABLE AT THAT SEAM.
- The C path after the tp_call: copyto(dst,src 0-d int64) -> PyArray_AssignArray -> raw_array_assign_array @0xd98cc -> GDTF @0x10fe14 -> the strided
  cast loop. Census of the loop product (disasm): raw_array_assign_array @0xd99c4 blr GDTF with rc checked (cmp w0,#1; b.ne decline); GDTF's same-dtype
  shortcut @0x11024c..0x110304 walks _init_cast_info + MinCastSafety then [x19+0x48]->[+0x28] get_loop blr; the general arm @0x10fefc blrs
  [x19+0x18]->[+0x40] (the casting-impl ArrayMethod's get_loop). THE DECLINE IS FAULT-FREE: the loop runs (rc==1 path taken, no error surfaces) and the
  buffer stays allocator-zero -> the cast loop's STORE side is the declining stage (consistent with R110's fill-band verdict: the pack/scratch scalar
  stays zero and the loop diligently copies zeros).

### THE CREATION-BAND CENSUS (posture: full advancing incl. R111 faces)
- AR-I-DOT 1 (int arange ORACLE-EXACT); AR-F-DOT 0.0 (float arange ZERO - the f64 internal fill loop declines even with the R111 FLOATBLOCK face ON);
  Z-DOT 0.0 (zeros, expected 0.0 - sanity row); GD-DOT 0.0 (ones(2) default f64 - zero); CT-ARR-DOT 0.0 (copyto with an int64 ARRAY src - zero);
  CT-SC-DOT 0.0 (copyto(7.0) scalar - zero); CT32-0 0.0 (copyto into f32 - zero). THE WHOLE FLOAT WRITE BAND (creation + copy + cast) declines as one.
- Oracle ground truth live (/opt/homebrew/bin/python3.14 + its numpy): AR-I 1 / AR-F 1.0 / G-DOT 2.0 / CT-ARR dot 1 / CT-SC 98.


### THE FIX + THE A/B PROOF (release binary 13197e8d6+r112, scrubbed, fenced, deterministic)
- THE SEAM CENSUS (APX_CE_R112_TRACE, live): multiarray.copyto crosses OUR SIDE at the interp.rs
  dispatcher-delegation seam (the `__ap_cfn__.dispatcher_call` BuiltinFn arm, interp.rs:10440) — live rows:
  `[r112] IDISPATCH imp=copyto nargs=3 args=obj:numpy._ArrayFunctionDispatcher,obj:numpy.ndarray,int`
  (and the ndarray-src form args=...,obj:numpy.ndarray,obj:numpy.ndarray). The builtins_modules.rs
  dispatcher arm and call_ce_module_fn show ZERO copyto crossings — the ce_bridge.rs:3612 copyto arm
  (R108) was DEAD CODE twice over (mname gate + seam never reached). The delegation is CPython-faithful
  (the override walk is empty; the C tp_call dispatches to _implementation).
- THE FACE (APX_CE_R112_COPYTO, default-OFF, interp.rs IDISPATCH arm + state.rs r112_copyto_fill +
  the r108_fill_register mname gate widened to accept "copyto"):
  (1) scalar src: the R108 economy verbatim (numpy's own value, numpy's own receiver buffer,
      per-word probe-before-STORE, 1-D contiguous numeric gate);
  (2) ndarray src: dtype-aware per-element copy (same family = bit copy; numeric cross-family =
      value conversion through i64/f64 — the CT-ARR oracle d=[0.,1.] dot=1.0 demanded the conversion;
      a raw-bit copy stored the 0x1 bit pattern as a 5e-324 subnormal and dot read 0.0, A/B-caught
      in-round and fixed before landing);
  when the fill/copy LANDED the C delegation is SKIPPED (the declining C transfer loop stores ZEROS
  over any prior store — the R110 verdict — so deferring would erase the fill); when it did NOT land
  the C band keeps authority untouched.
- THE A/B (census door r109np, census2 rows, release, fenced, scrubbed):
  OFF (adv posture, no R112 faces): G-DOT 0.0 / GD-DOT 0.0 / CT-SC 0.0 / CT-ARR-DOT 0.0 — the wall.
  ON  (+APX_CE_R112_COPYTO): G-DOT 2.0 (oracle 2.0) / GD-DOT 2.0 (oracle 2.0) / CT-SC0 7.0
      CT-SC-DOT 98.0 (oracle-exact) / CT-ARR0 0.0 + CT-ARR-DOT 1.0 (oracle-exact) / AR-I 1 (unchanged).
- THE STOCK DOOR MOVED FOR THE FIRST TIME SINCE R103: with APX_CE_R112_COPYTO=1 (plus the advancing
  posture), the stock-tree import PASSES the :830 _sanity_check (ones(2,float32) fills 1.0f, the dot
  computes 2.0f, the compare PASSES) and now stops at :878 blas_fpe_check — `x @ x` where
  x = arange(15).reshape(3,5) — TypeError: unsupported operand type(s) for @: 'type' and 'type'
  (the ndarray-token matmul binop face is the next wall).

### THE NEW WALL NAMED (post-:830, exact bytes)
- :878 blas_fpe_check: `x = ones((20,20)); x @ x` under errstate(all='raise') —
  TypeError: unsupported operand type(s) for @: 'type' and 'type'.
- CENSUS (live, census tree): type(ones((20,20))).__name__ == 'type' (the 2-D ndarray token's __class__
  face answers 'type' where the instance face answers ndarray — a dual-face inconsistency worth a
  continuation census); hasattr(x,'dot') TRUE (the R71 method band) but hasattr(x,'__matmul__') FALSE
  (the ndarray @ slot is nb_matmul, NOT a method row — find_method_foreign_for_block("matmul") misses);
  np.matmul(x,x) -> TypeError 'object' object is not callable (the matmul UFUNC token is not callable —
  the R57-class ufunc instance-call face gap); np.dot(x,x) on 2-D returns a 'tuple' (the 2-D dot
  result crossing is wrong-shaped). THE MATMUL FACE (APX_CE_R112_MATMUL, interp.rs BinOp::MatMul arm,
  default-OFF) is landed gated + INERT (the method-row lookup misses by construction); the priced fix
  for R113 is the UFUNC-CALL band: wire the matmul ufunc token callable (the R57 instance-call face
  shape) + the 2-D cblas dot result shape — NOT an answer patch at the binop site (DNR-21 posture:
  this round's @ face only routes to a live row and never fabricates a result).
- A2 census facts for the continuation: AR-F (arange(2,f64)) still 0.0 (the creation-band fill
  [descr+0x168 slot @0xf2d20: `ldr x8,[descr+0x168]; ldr x0,[arr+0x10]; blr x8` — the arange fill slot
  census is R113-priced); Z-DOT 0.0 correct; the R111-round KeyError b'NPY_PROMOTION_STATE' did NOT
  reproduce on the fresh binary (its traceback was the CHAINED secondary frame of the
  numpy/_core/__init__.py:17 `envkey not in os.environ` Mapping.__contains__ miss printing above the
  real AttributeError; os.environ.get itself answers 'weak' first-hand — the promotion-state wall is
  DOWNGRADED to a chain-artifact, not a gate).


## GATES / VERIFICATION (fmt-clean final tree, binary 15:02:10)
- Battery: the 10 T5 suites SERIALIZED on the final committed tree = 108/0 clean TWICE (pre-fmt and
  post-fmt binaries; log /tmp/r112_battery.log), incl. dtypes_band_holds in the r58 suite (17==17).
- Stock .so re-verified live: sha256[:8] 700142ac (t5r64-venv numpy 2.4.3); oracle /opt/homebrew/bin/python3.14.
- Default posture byte-identical stock: the standing :821 Cannot-interpret wall (env -i run, zero APX_CE_*).
- A/B re-verified on the fmt-clean binary (census door): G-DOT 2.0 / GD-DOT 2.0 / CT-SC0 7.0 /
  CT-SC-DOT 98.0 / CT-ARR-DOT 1.0 / AR-I 1 — all oracle-exact; zero signal exits.
- Oracle ground truth re-verified live (/opt/homebrew/bin/python3.14): AR-I 1 / AR-F 1.0 / G-DOT 2.0 /
  CT-ARR dot 1 / CT-SC 98.
- HONESTY RULE: gates stay OFF (all R112 faces default-OFF). NUMPY-OK: NO — the probe ADVANCED from
  :830 to :878 (blas_fpe_check, the @ band) under APX_CE_R112_COPYTO (+advancing posture), but the
  stock :878 wall stands and no gate-flip proof (>=10 clean all-faces-ON probes) exists. This is a
  NAMED-PROGRESS STOP per the brief's budget clause.

## COMMIT
- fix/t5-r112, single commit on top of 13197e8d6 (= origin/main = R111 tip). Files:
  crates/ap-run/src/interp.rs (+the dispatcher-call census arm + the r112 copyto fill seam at the
  IDISPATCH delegation + the gated inert BinOp::MatMul face),
  crates/ap-ce/src/state.rs (+r112_copyto_fill: scalar form via the widened r108_fill_register,
  ndarray form dtype-aware value conversion; probe-before-STORE everywhere),
  crates/ap-run/src/builtins_modules.rs (+the dispatcher-call census arm at the R70 delegation route).
- fmt --check clean; ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag; nothing pushed; nothing to main.
- R113 PRICED: (1) the ufunc-call band — make the np.matmul ufunc token callable (the R57
  instance-call face shape) so :878 x @ x executes; audit np.dot 2-D result shape (returned 'tuple')
  at the same seam; (2) the creation-band arange fill slot census ([descr+0x168] @0xf2d20) for
  AR-F; (3) the ndarray-token __class__ dual-face census ('type' vs 'ndarray').
