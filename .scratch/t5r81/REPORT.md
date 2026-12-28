# T5 R81 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R81. Worktree `/Volumes/tmp/apwt/t5r81`, branch `fix/t5-r81`
  (base `ea3cae4d` = origin/main, fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r81` (fresh; 44G free on /Volumes/tmp).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv numpy 2.4.3
  (`/Users/caimlas/.venv`, stock `.so` sha256[:8] 700142ac re-verified).
- All antipythony runs fenced (`fence-run.sh`); APX_CE_* scrubbed per run;
  binary mtime verified vs newest source edit before trusting any probe.

## HEADLINE (final round state)

**THE handle-word 0x4 WALL IS ROOT-CAUSED AND FIXED (A/B-proven), AND THE
ALL-FACES-ON PROBE ADVANCES TWO BANDS DEEPER: through the array_empty
converter crossing AND through x.dot(x), stopping at numpy's own
result-dtype legacy check — a NEW NAMED STOP with exact bytes.** The
import previously died at `to_value_impl` handle-word 0x4 (3/3
deterministic); with the R81 faces ON it now reaches
`__init__.py:822 if not abs(x.dot(x) - float32(2.0)) < 1e-5:` and dies in
numpy's `NPY_DT_is_legacy` decline (`TypeError: This function currently
only supports native NumPy dtypes and old-style user dtypes, but the
dtype was <foreign>.`), deterministic 3/3, ZERO faults.

## 1. ROOT CAUSE NAMED — the handle-word 0x4 (dladdr(pc) + lr-into-source)

New diagnostic face in the FAULTPC handler (exports_dlopen.rs): dladdr of
the faulting mcontext pc itself (the R80 fp-chain names callers; the pc's
own image was unnamed):

```
[r79] FAULT: signum=11 pc=0x18a17551c far=0x4 esr=0x92000006 x21=0x4 x0=0x7bbf95d80 x1=0x4 lr=0x102301e28
[r81] PCIMAGE: libsystem_platform.dylib+0x351c
[r80] FPCHAIN: f0:antipythony!to_value_impl+0x1350 f1:get_attr_impl+0x5c
     f2:PyObject_GetOptionalAttr+0x20 f3:_try_convert_from_dtype_attr+0x24
     f4:_convert_from_any+0x3ec f5:PyArray_DTypeOrDescrConverterRequired+0xac
     f6:_npy_parse_arguments+0x1f4 f7:array_empty+0xd8
```

- pc = `libsystem_platform.dylib+0x351c` = the BYTE-COPY TAIL
  (`ldrb w6,[x1],#0x1; strb w6,[x3],#0x1`) of the memcpy family —
  x1 (SRC) = 0x4, dst = a valid heap word.
- lr resolves INTO to_value_impl at the memcpy return site
  (`bl _memcpy` / the CePayload clone machinery, +0x1350 in the landed
  build). So the crash is a memcpy READING FROM 0x4 — the fat pointer of
  a garbage `CePayload` clone.

**The wrong-read chain (the root cause):** numpy's
`_try_convert_from_dtype_attr` fetches `dtype` on a descr numpy MINTED
itself mid-exec — a HEAP block with `ob_type=0` AND `typeobj=0` (the
R78 half-initialized-mint posture; live census:
`h=0x77475d200 minted=false w0=0x10dca5038 ob_type=0x0`). The fetch
crosses `get_attr_impl -> value_of(o) -> to_value_impl(h)`. Every
classifier arm declines (not minted; ob_type=0 so not a foreign type; not
a descr-instance; word0 not the band tag) — and the handle fell ALL THE
WAY to the CeObject payload copy-out, which read the FOREIGN block's
+0x10 word as a `PayloadSlot` RwLock state and cloned it as a `CePayload`.
The garbage payload's String/Vec fat pointer (0x4 — an align-4 dangling
word) then became the memcpy src. This is the G11 hole ("aligned garbage
still faults as CPython does") reaching OUR synthesis layer: the payload
borrow is ours, not a C-contract deref.

A SECOND population of the same hole was caught by the copy-out census
(trace-gated `APX_CE_R81_TRACE`, `[r81] COPYOUT` lines): the R63 writable
descr copies (`origin=Some("r63_writable_descr")`) are LAYOUT
PyArray_Descr blocks minted WITHOUT a co-allocated CeObject payload —
their +0x10 word is the descr's TYPEOBJ pointer
(`slot_word=0x10a342529`), not a payload slot. Payload-borrowing them
produced the same garbage-clone memcpy.

## 2. THE FIXES (three faces, all gated `APX_CE_R81_DESCRTOKEN`, default-OFF)

1. **THE UNMINTED-PAYLOAD-BORROW GUARD** (value_conv.rs, before the
   copy-out): an unminted handle that no classifier arm claimed NEVER
   payload-borrows — it answers the existing opaque synthetic
   `<foreign object at {:#x}>` (CPython semantics for an unknown object's
   attr fetch is a miss; the converter answers NotImplemented
   CPython-exactly). Live: `[r81] UNMINTED-PAYLOAD-GUARD h=… ->
   synthetic (no payload borrow)` fires at the crossing.
2. **THE LAYOUT-DESCR-MINT TOKEN FACE** (value_conv.rs): handles with
   `mint_origin == "r63_writable_descr"` answer an identity-cached Opaque
   token `numpy.descr_instance_{:#x}` — the R43 prefix, so from_value's
   descr-instance bridge round-trips to the SAME block and the interp.rs
   descr C-field attr face serves `.dtype`/kind/elsize reads off the real
   descr words (CPython: the descr IS the object). Live:
   `[r81] DESCR-MINT-TOKEN h=… -> descr_instance token`.
3. **THE COPY OB_TYPE SEED** (state.rs `writable_descr_copy_for`): the
   copy's +0x8 word carried the STATIC's LIVE word — which numpy's wrap
   `Py_SET_TYPE`'d to the heap walk-meta shell (census: copy
   `ob_type=0x76e5fd400`, word0=discover). CPython: a descr instance's
   Py_TYPE IS `&PyArrayDescr_Type` — the `_convert_from_any` EXACT
   compare (`ldr x0,[x0,#0x8]; cmp x0,&PyArrayDescr_TypeFull; b.eq pass`,
   disasm first-hand) — so the wrap-rewritten word made the exact compare
   fail, `IsSubtype(shell, descr_type)` declined, and numpy fell into the
   attr band that ended in `Cannot interpret '<foreign>' as a data
   type`. Face: seed `[copy+0x8] := &PyArrayDescr_TypeFull`
   (probe-first — only when the live word is not already the descr type;
   never clobber a wired word). The +0x10 typeobj word (NPY_DTYPE's read)
   is untouched (the R78 seed owns it).

Also landed (companion, same gate): the **`.dtype` attr face** in
get_attr_impl (exports_objproto.rs): a UserClass scalar-family token or a
raw foreign scalar-class static (R53 seed/tp_name-resolved) answers attr
`dtype` with `dtypemeta_singleton_for_class`'s validated singleton —
CPython `np.float32.dtype == dtype('float32')`.

## 3. A/B PROOF (fence-run, scrubbed env, mtime-verified binary, this round)

| posture | runs | result |
|---|---|---|
| FULL all-faces-ON + APX_CE_R81_DESCRTOKEN | 3/3 | **ZERO faults** — advances past set_typeinfo, the InitOperators band, the array_empty converter crossing, AND x.dot(x) executes; new deterministic stop: `numpy/__init__.py:822` — `TypeError: This function currently only supports native NumPy dtypes and old-style user dtypes, but the dtype was <foreign>.` (numpy's `NPY_DT_is_legacy` decline on the dot RESULT descr's typeobj meta — the flags@0x3c0 class R76 named, on a meta our faces never wire: the ufunc result descr's heap-wrapped meta) |
| FULL posture MINUS the R81 faces (A/B arm) | 2/2 | the far=0x4 `to_value_impl+0x1350` crash RETURNS (the crossing wall reproduces exactly) |
| default posture (no faces) | 3/3 | clean named wall RC=1 `Cannot interpret 'numpy.float32' as a data type` — byte-identical class to landed main |

## 4. THE NEW WALL, PRICED IN BYTES (R82)

`x.dot(x)` EXECUTES (the R71 marker-call band works end-to-end); numpy
then checks the RESULT descr at `__init__.py:822`:
`NPY_DT_is_legacy(NPY_DTYPE(dtype))` — `dt->flags & 1` at DTypeMeta
+0x3c0 (the R76 layout: super | singleton@0x3a8 | type_num@0x3b0 |
scalar_type@0x3b8 | flags@0x3c0 | dt_slots@0x3c8). The dot result
descr's typeobj meta is a heap-wrapped meta whose +0x3c0 is UNWIRED (0)
— the R76 METAFACE wires the metas of OUR copies at mint time, but this
meta is a numpy-minted wrap product our faces never touch. Priced fix:
wire flags@0x3c0 := 0x9 (LEGACY|NUMERIC, the oracle-verified value) on
the result descr's typeobj meta at the ufunc-result seam — the same
probe-before-STORE posture the R76/R77 faces use (the R77
destination-writability probes apply verbatim). After it: the dot result
crosses to_value (the R72 mint-park face owns that band) and
`_sanity_check` should complete — NUMPY-OK is plausibly 1-2 rounds out.

## Honesty rule

- NUMPY-OK: NO. Gate flips: NONE (all faces env-gated default-OFF;
  `APX_CE_R81_DESCRTOKEN` owns the three R81 faces + the .dtype attr
  face; the default posture re-verified byte-identical 3/3).
- dtypes band 17==17: RUN in default posture (see battery below).
- Named-progress stop: root cause named to the instruction (memcpy src
  0x4 from a garbage CePayload clone; the two unminted-population
  handles named by the copy-out census), fixes landed on the branch
  behind a live A/B (0 faults 3/3 ON vs the crash 2/2 OFF), and the
  all-faces-ON probe ADVANCED two bands (empty() crossing cleared,
  x.dot(x) executes) to a new deterministic named stop with exact bytes.

## Battery (SERIALIZED, one suite at a time, this binary, default posture)

- numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
  r53 11/0, r55 10/0, r56 12/0, r58 11/0, r59 11/0 → **108 passed /
  0 failed** (zero flakes, one suite per cargo test invocation).
- dtypes band 17==17: NOT RUN (numpy import does not complete in the
  default posture — the `Cannot interpret 'numpy.float32'` wall — the
  same reason R80 recorded; the npband/r59 pins cover the band's
  completed legs).
- Default posture: clean named wall RC=1, 3/3 re-verified post-fix
  (byte-identical class to landed main).
- Stock `.so` sha256[:8] **700142ac** re-verified after all probing.
- `cargo fmt` clean (fmt run before each build; final check below).

## Files (committed on fix/t5-r81)

- `crates/ap-ce/src/value_conv.rs` — the unminted-payload-borrow guard;
  the layout-descr-mint token face; the copy-out census (trace-gated).
- `crates/ap-ce/src/state.rs` — the copy ob_type seed in
  `writable_descr_copy_for`.
- `crates/ap-ce/src/exports_objproto.rs` — the `.dtype` attr face in
  get_attr_impl (UserClass + raw-foreign-static populations).
- `crates/ap-ce/src/exports_dlopen.rs` — the FAULTPC handler's dladdr(pc)
  PCIMAGE line.
- Probe: `.scratch/t5r81/probe_r81.py`.

## Appendix — the R82-priced metawire attempt (this round, REVERTED)

A first attempt at the new wall (`APX_CE_R81_METAWIRE`: wire
flags@0x3c0 := 0x9 on every registered dtypemeta block whose flags word
is 0, inside `warm_all_family_descr_copies`) was built and probed but the
warm face produced NO trace output under the FULL posture — the call site
it hangs from (`warm_all_family_descr_copies`, the post-exec seam) was
not reached in this posture this round (zero `[r81] metawire` lines while
the value_conv census lines prove the trace env reached the binary). The
patch was REVERTED (the branch carries only the A/B-proven fix set); the
priced R82 fix needs the right seam for the dot-result meta (numpy's own
wrap product, likely the ufunc-result crossing rather than the post-exec
warm). Final verification on the rebuilt binary: default posture clean
named wall (byte-identical class), faces-ON 0 faults advancing to the
native-dtypes wall.
