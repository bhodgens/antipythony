# T5 R58 — the PyType_IsSubtype scalar-class face (gh #600)

STATUS: LANDED (root-cause round — the wall stands, the bytes are on the branch)
Branch: fix/t5-r58 @ 4fa2d91a (parent: origin/main db68d3b3, verified tip)
Worktree: /Volumes/tmp/apwt/t5r58 ; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r58 (absolute, fresh)
NOTHING pushed to main. No NUMPY-OK this round; probe posture unchanged-but-verified.

## Final probe (fenced, default posture, committed-tip binary)

```
DTYPE-RESOLVE-STOP
ISSUB NO-NP
DONE
RC=0 PEAK_RSS_KB=192
```

Stop (unchanged from R57): numpy/__init__.py:821 _sanity_check ->
ones(2, dtype=float32) -> numeric.py:232 empty(...) ->
`TypeError: Cannot interpret '<class '__main__.numpy.float32'>' as a data type`

## FIRST-HAND GROUND TRUTH (this round's deliverable)

Image: venv numpy `_multiarray_umath.cpython-314-darwin.so`, sha256[:8]
700142ac (verified stock after every run).

1. THE SEAM (objdump `_convert_from_any` @0x101654):

```
101668: adrp x8, 0x2f0000 ; ldr x8,[x8,#0x228]  ; (a) op == *GOT static?
101670: cmp x0, x8 ; b.eq 0x1018ac
10167c: ldr x0,[x0,#0x8]                        ; x0 = op->ob_type
101680: adrp x8,0x301000; add x8,x8,#0x510      ; x8 = &PyArrayDescr_TypeFull
101688: cmp x0,x8 ; b.eq 0x1016a4               ; (b) descr-instance: accept
101694: adrp x1,...#0x510
10169c: bl 0x287988                             ; PyType_IsSubtype(ob_type, TypeFull)
1016a0: cbz w0, 0x1016f4                        ; FALSE -> class walk band -> the TypeError tail
```

2. THE BINDING (lazy-bind decode, byte-for-byte): stub 0x287988 loads
`__la_symbol_ptr` 0x2f46a0 -> stub_helper 0x289050 -> lazy-bind opcode
stream whose symbol string is `PyType_IsSubtype` (bytes read from the
file). `DYLD_PRINT_BINDINGS` confirms
`bind#372 -> 0x… <antipythony/_PyType_IsSubtype>` — numpy's call lands
on OUR export.

3. THE LIVE TRACE (APX_CE_R58_TRACE): at the failing seam numpy queries
`IsSubtype(a=<our runtime metaclass face>, b=&PyArrayDescr_TypeFull)`,
then `b=&PyArrayDTypeMeta_Type`, then `b=base+0x30408` (the class-band
float-arrtype static). The `a` is the metaclass because the dtype ARG
numpy received is a minted TYPE TOKEN (its [+8] word is the metaclass
handle), not a descr.

4. ROOT CAUSE (the round's finding): `from_value`'s singleton face
misses for numpy.float32 — the registry's Float32 dtypemeta block
carries **+0x3A8 = 0** (the legacy wrap-copy landed on our image with
an UNWIRED singleton tail; only Int64DType's tail is wired — trace:
30 singleton HITs all `numpy.dtypes.Int64DType`). So the dtype arg
round-trips as a token, identity cmp fails, IsSubtype answers 0, and
the convert band raises the wall.

5. A/B hazards proven (do NOT re-land without reading):
   - Answering TRUE for the runtime metaclass face (the descr/class
     unification posture): `_convert_from_any` returns the minted token
     as the descr -> PyArray_Empty faults on [+0x3c8] -> SEGV 3/3.
     UNLANDED.
   - Answering the family's STATIC descr (word0-tag-gated) still SEGVs
     PyArray_Empty downstream (the wrap is half-applied on our image:
     live [FLOAT_Descr+8] = a heap word, NOT &PyArrayDescr_TypeFull —
     numpy's own wrap rewrote the static's ob_type). Gated
     APX_CE_R58_STATICFB, default OFF, landed for the next round.
   - Wiring the walk shell into the whole static band's +0x3c8 tails
     SIGBUSes the run (the R14 lesson is LONG-only). UNLANDED, 3/3.
   - Calling value_of(a) without the minted-handle probe SEGV'd at
     startup 1/1 — the landed face gates on apx_foreign_cpython_object
     first (the R52 rule held).

## LANDED (branch fix/t5-r58, commit 4fa2d91a)

- `crates/ap-ce/src/exports_pydantic.rs` — PyType_IsSubtype: the
  scalar-class registry face. A minted scalar-family token (the T5-R53
  dtypemeta registry, short/dotted per the R49 contract) queried
  against the image's &PyArrayDescr_TypeFull / &PyArrayDTypeMeta_Type
  answers TRUE (CPython-faithful: the metatype's tp_base identity).
  Probe-before-deref: the minted-handle gate runs BEFORE value_of.
  Gate: APX_CE_R58_ISUBTYPE_OFF.
- `crates/ap-ce/src/state.rs` — dtypemeta_singleton_for_class: the
  static-descr fallback (unwired +0x3A8 -> family static descr via the
  0x78-stride band table, word0-tag identity gate, plausible-tail
  requirement). GATED default-OFF (APX_CE_R58_STATICFB) — see hazard 2.
  Plus APX_CE_R58_TRACE diagnostics at the singleton face.
- `crates/ap-cli/tests/t5_r58_issubtype_differential.rs` — the R58 pin:
  (a) the NO-CRASH pin (the run must stop EXACTLY at the named dtype
  wall or complete — never the SEGV/SIGBUS class the A/B exposed),
  (b) the dtypes-band guard (through-the-wall posture; >=16/25 once
  NUMPY-OK), (c) the oracle sanity row
  (/opt/homebrew/bin/python3.14: issubclass(np.float32, np.generic) is
  True). RED on the parent tip (DTYPE-RESOLVE-STOP), same recorded
  posture on this tip — the round deliverable is the bytes.

## Band gates (committed-tip binary, release, all green)

| suite | result |
|---|---|
| t5_npband_differential | 10/0 |
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_r50_slotwrap (R50 pin) | 11/0 |
| t5_r53_scalarmethod (R53 pin) | 11/0 |
| t5_r55_cpudispatch (R55 pin) | 10/0 |
| t5_r56_unionsub (R56 pin) | 12/0 |
| t5_r58_issubtype (R58 pin) | 11/0 |

Total 97 passed, 0 failed. Zero signal exits in the default posture
(fenced; peak RSS 192 KB on the probe). numpy .so sha 700142ac stock
(verified post-run). `cargo fmt --all --check` clean. Binary mtime
newer than every touched source (verified).

## NEXT ROUND (the priced fix, bytes in hand)

The Float32 wrap-copy machinery is the wall: numpy's
dtypemeta_wrap_legacy_descriptor heap copies land with unwired
singleton tails (+0x3A8 = 0) and rewrite the static descrs' ob_type
(+8) to heap words. The fix must make from_value answer a descr-shaped
block for np.float32 whose [+8] identity-walks and whose +0x3c8 chain
is the real per-family dt_slots (numpy's own wrap product, repaired
the R21/R22 way at the copy SOURCE — proto+0x80 — rather than
per-static). Candidate faces, in order:
1. Repair the wrap-copy SOURCE words (proto word0 + proto+0x80) for
   the full band (the R21/R22 faces exist for LONG; extend).
2. After numpy's own wrap runs, re-wire [static+0x3A8] per family from
   the wrap copies (probe-first).
3. Re-try the static-descr fallback (gate exists) once 1–2 land.

## Round log

- [t0] worktree cut from db68d3b3; offsets module read; build started.
- [t0] seam disassembly + lazy-bind symbol decode (PyType_IsSubtype).
- [t1] RED pin landed and confirmed RED on the parent tip.
- [t1..t3] face iterations (registry face; metaclass face — unlanded;
  static fallback — gated) with A/B evidence per hazard above.
- [t4] band battery green 97/0; fmt clean; commit 4fa2d91a on
  fix/t5-r58 only; nothing to main.
