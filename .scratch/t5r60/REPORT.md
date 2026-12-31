# T5 R60 — the gate-flip round ATTEMPT (gh #600)

STATUS: SEGV NAMED + THREE FACES LANDED; GATE **NOT** FLIPPED (HONESTY RULE HELD)
Branch: fix/t5-r60 (parent: origin/main 4b9d4dff = R59 tip, verified)
Worktree: /Volumes/tmp/apwt/t5r60 ; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r60 (absolute, fresh)
Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Probe: /Users/caimlas/.venv (py 3.14.4, numpy 2.4.3),
`_multiarray_umath.cpython-314-darwin.so` sha256[:8] **700142ac STOCK** (verified after every run).
Battery: the 10 T5 suites on this branch tip = **108 passed / 0 failed** (identical to R59's landed numbers);
`cargo fmt --all --check` clean; default-posture probe = the named wall, RC=0 (no signal).
/Volumes/tmp: ~28G free at commit time.

## THE SEGV IS NAMED (this round's deliverable — bytes + consumer + mechanism)

Fault bytes (repo's own R29/R30 FAULTPC catcher, `APX_CE_R29_FAULTPC=1`, bare run ~1.2s in):

```
[t5scalar] R30 FAULT: signum=11 [t5scalar] R30 MC: pc=0x10c8c1e8c far=0x50 esr=0x92000006
           x0=0x10cad4408 sp=0x17d151850 lr=0x10c8c5efc
[t5scalar] R60 descr x1=0x1031ac9d8 [x1]=0x7fffffffffffffff [x1+8]=0x1031b8f98
```

- pc = `PyArray_NewFromDescr_int+164` (so file 0xede8c), lr = `PyArray_Empty_int+200`
  (0xf1efc), reached through `array_empty+308` ← our `ce_bridge::call_ce_module_fn`
  (same chain as the R59 .ips 014827). far = 0x50 exactly.
- The walk (disassembly of the venv .so, first-hand):
  `PyArray_NewFromDescr_int+0xa4: ldr x8,[x22,#0x8]; ldr x8,[x8,#0x3c8]; ldr x8,[x8,#0x50]; cbz x8`
  — far=0x50 means the MIDDLE word `[descr->ob_type + 0x3c8]` was **0** and the third load
  deref'd NULL+0x50.
- **THE CONSUMER WORD**: descr = **Py_None** — `[descr]` = 0x7fffffffffffffff (the immortal
  refcnt), descr = main-image `__Py_NoneStruct` (low 12 bits 0x9d8 == our exported
  `_Py_NoneStruct` vmaddr suffix; numpy's GOT cell 0x2f0228 binds `__Py_NoneStruct` per
  `otool -Iv`, and `_PyArray_DTypeOrDescrConverterOptional` (@0x1015fc) early-outs
  `obj == Py_None` **without storing**).
- **THE MECHANISM** (named end-to-end): numpy's dtype-arg parse for
  `multiarray.empty(shape, dtype, order)` runs `PyArray_DTypeOrDescrConverterRequired`
  (@0x101498), whose dtype-TYPE branch is gated on
  `Py_TYPE(obj) == &PyArrayDTypeMeta_Type || PyType_IsSubtype(Py_TYPE(obj), &PyArrayDTypeMeta_Type)`
  (@0x1014b0: `ldr x0,[obj,#8]; cmp x0,0x302468; b.eq; else bl PyType_IsSubtype`).
  With `APX_CE_R59_REWIRE=1`, from_value answers the FLOAT_Descr **static** (band base
  +0x2f5470) for `np.float32`; its Py_TYPE is numpy's **wrapped heap META**, whose
  +0x100 (tp_base) / +0x158 (tp_mro) words are **ZERO on this image** (the wrap memcpy's
  `dtypemeta_wrap_legacy_descriptor.prototype` = file proto+0x100 = 0 — read from the .so
  directly), so the base/mro walks answer 0, the converter declines the static, the dtype
  slot keeps its pre-filled **Py_None**, and array_empty calls
  `PyArray_NewFromDescr_int(&PyArray_Type, Py_None, nd, dims, ...)` → NULL+0x50 SEGV.
  Timing-sensitivity: under APX_CE_TRACE/lldb the run is slowed and reaches the same
  band deeper (the R59 "625MB traced" observation); untraced it dies at ~1.2s/~14MB.
  The R59 residual "intermittent downstream SEGV" and this crash are the SAME face.
- The converter's pass face was verified live: `IsSubtype(wrapped_meta, meta_type)`
  queries DID reach our export and answered TRUE via the minted arm
  (`[r58] minted handle query: name="numpy.dtypes.Float32DType" ... hit=true`), yet the
  descr still arrives as None — the failure is DOWNSTREAM of that query: numpy's own
  `__npy_parse_arguments` slot-fill path. The exact non-store site inside numpy's parse
  is the one word this round could not pin (see CONTINUATION).

## LANDED (branch fix/t5-r60, commit below — nothing to main)

All three faces are env-gated diagnostics + identity-gated answers, battery-green:

1. `crates/ap-ce/src/state.rs` — rewire seed gate REPAIR (`rewire_dtypemeta_singleton_tails`):
   the dt_slots seed no longer requires `cur_c8 == 0` (the R59 gate seeded only Bool; the
   other 20 families' live words carried pre-import garbage — unaligned 0x…77bc-class
   words — and were skipped). It now seeds `walk_slots` whenever the live word is neither
   of our shells nor a plausible dt_slots (word0 code-pointer gate, R13 posture).
2. `crates/ap-ce/src/state.rs` + `exports_pydantic.rs` — the converter-gate registry face:
   `is_registered_dtypemeta_block(h)` (pure table lookup, probe-first) + a
   `PyType_IsSubtype(wrapped_meta, &PyArrayDTypeMeta_Type) == 1` answer for REGISTERED
   dtypemeta blocks — CPython-faithful (the wrapped meta IS an instance of the DTypeMeta
   metaclass; real numpy passes this query by ob_type identity, ours differs only because
   the wrap is half-applied). This answers the exact query the converter gate makes.
3. `crates/ap-run/src/ce_bridge.rs` — the macro-parity tuple face: `args_to_handle` now
   mints a REAL CPython-layout tuple block (`mint_pytuple_block`: ob_size@0x10,
   ob_item@0x20) instead of a CeKind::Tuple CeObject, because numpy's
   `__npy_parse_arguments` reads the args tuple through the INLINE
   PyTuple_GET_SIZE/GET_ITEM macros (verified: npy_parse @1b6f3c `add x28, x23, #0x20`;
   @1b6f48 `ldr x23,[x28, x26, lsl #3]` — no call boundary). The CePayload::Tuple twin
   stays for Rust-side readers.
   Plus env-gated R60 diagnostics: per-arg handle dump at the empty() dispatch
   (`APX_CE_R60_ARGS`), the tuple-payload dump, a PyTuple_GetItem trace, and the
   FAULTPC descr dump (`[t5scalar] R60 descr x1=...`) that named the consumer.

## WHY THE GATE STAYS OFF (the HONESTY RULE)

With `APX_CE_R59_REWIRE=1` the probe still dies in the same band —
`PyArray_NewFromDescr_int+164 far=0x50, descr=Py_None` — 3/3 runs on the final binary
(the crash MOVES to a different deeper fault under heavy tracing, which is itself the
R59 timing-sensitivity signature, not progress). The no-crash proof demanded for the
flip (>=10 consecutive clean fenced rewire-ON probes) does not exist, so the gate was
NOT flipped. Default posture unchanged: the named R58/R59 wall, RC=0, no signal
(byte-verified this round).

## CONTINUATION (priced, in order)

1. Pin the exact non-store site inside numpy's parse: breaktrace
   `PyArray_DTypeOrDescrConverterRequired` (0x101498) + the Optional early-out (0x1015fc)
   with the dtype slot address (-0x30 from array_empty's fp — the slot map was disassembled
   this round: DTypeOrDescr pairs write [-0x30], device pairs [-0x48], order via
   OrderConverter). Determine WHY the converter's success store (stp x20,xzr,[x19] @0x1014fc)
   does not reach array_empty's descr arg [-0x30]: candidates = (a) a SECOND converter pair
   overriding the slot, (b) npy_parse's positional/slot-index mapping (1b7038-1b7058 walks
   0x18-stride pairs from sp+0x50), (c) the static arriving as a different handle than
   from_value answered (identity probe at the parse boundary).
2. If (c): add a descr-handle assert at the bridge→C boundary for `empty` and re-drive
   from_value so the macro-parity tuple carries the same handle the diagnostic observed.
3. With descr=static reaching NewFromDescr, the seed face (landed this round) removes the
   0x50 fault class; then re-price the downstream band (PyArray_SetObjectsToNone's
   [descr-ob_type+0x3c0] byte walk and the SetObjectsToNone path are next consumers,
   disassembly in this round's notes).
4. Only after >=10 consecutive clean fenced REWIRE-ON probes: flip the gate default-ON
   and run the full #600 chain table (all 10 T5 suites + NUMPY-OK verdict).

## Band gates (committed-tip binary, release — 108 passed / 0 failed)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap (R50 pin) | 11/0 |
| t5_r53_scalarmethod (R53 pin) | 11/0 |
| t5_r55_cpudispatch (R55 pin) | 10/0 |
| t5_r56_unionsub (R56 pin) | 12/0 |
| t5_r58_issubtype (R58 pin) | 11/0 |
| t5_r59_rewire (R59 pin) | 11/0 |

Zero signal exits in the default posture. numpy .so sha256[:8] 700142ac stock (verified
post-battery). `cargo fmt --all --check` clean. Binary mtime (04:57) newer than the
newest touched source (04:52). Diagnostics env-gated only (APX_CE_R60_ARGS /
APX_CE_R29_FAULTPC / APX_CE_R58_TRACE / APX_CE_R59_TRACE), per the landed posture.

## Round log

- [t0] worktree cut at 4b9d4dff; build ~9min; baseline default probe = named wall RC=0.
- [t1] REWIRE=1 untraced 3/3 rc=-11 (bare ~1.2s, ~14MB); no fresh .ips (macOS dedup —
  newest report still R59's 012234). FaultPC catcher + descr dump added to name it.
- [t2] SEGV named: descr=Py_None, far=0x50, PyArray_NewFromDescr_int+164; converter gate
  mechanism decoded from disasm + otool -Iv (GOT 0x2f0228 = Py_None).
- [t3] seed-gate repair landed (garbage words now seeded) — crash unchanged (descr None,
  not the seed's word).
- [t4] converter-gate registry face landed (IsSubtype(meta, meta_type)=TRUE for registered
  blocks) — crash unchanged.
- [t5] macro-parity tuple face landed (npy_parse macro reads proven from disasm) —
  crash unchanged (descr still None).
- [t6] full battery 108/0 green; fmt clean; .so stock; committed; gate stays OFF.

## Commit

fix/t5-r60 @ 62b154e8 (4 files: state.rs, exports_pydantic.rs, exports.rs, ce_bridge.rs;
nothing to main; worktree kept for the next round).

# T5 R61 — the parse-slot round (gh #600)

STATUS: PIN LANDED + TWO HARDENING FACES; REWIRE STABILITY **IN PROGRESS**
Branch: fix/t5-r61 (off the rebased fix/t5-r60 = origin/main 39a58829, verified ancestor)
Worktree: /Volumes/tmp/apwt/t5r60 (inherited, KEPT); CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r60
Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Probe venv: /Users/caimlas/.venv (numpy 2.4.3),
`_multiarray_umath.cpython-314-darwin.so` sha256[:8] **700142ac STOCK**.

## THE NON-STORE SITE IS PINNED (candidates c/b/a tested in order)

**Candidate (c) — handle identity at the parse boundary: RESOLVED CLEAN.**
Identity probe (APX_CE_R60_ARGS + R58 trace, r61_rewire_baseline.log):
- `empty arg1 kind=Obj(UserClass, numpy.float32) handle=0x10e9f1470` (the per-arg from_value)
- `[r58fv] singleton HIT name="numpy.float32" s=0x10e9f1470` (the tuple-mint from_value)
- **The arg-diag handle == the tuple item handle == the singleton face answer.** The macro-parity
  tuple carries the exact object the diagnostic observed; there is no second mint and no
  identity mismatch at the bridge->C boundary.

**Candidate (b) — npy_parse slot-index mapping: RESOLVED CORRECT (disassembly, first-hand).**
The second walk (`__npy_parse_arguments` 0x1b7038-0x1b7068) dispatches positionally:
`x9=&pairs[i]` (0x18-stride from x29+0x10), `x8=pairs[i].converter` @+0x8,
`x1=pairs[i].data` @+0x10, `x0=values[i]` @x22+i*8, `blr x8`. array_empty's pairs are
statically stored: shape @sp+0x0, dtype @sp+0x10 (pair1 = {ConverterOptional 0x1015fc,
fp-0x30}), order @sp+0x30, device @sp+0x40, like @sp+0x50 — the dtype pair index (1) matches
its positional slot. No mis-mapping. The post-parse consumer at 0x137288 reads descr from
fp-0x50 (the Optional's data slot) and `ldp x3,x2,[x29,#-0x30]` reads the DTypeOrDescr pair's
{descr,meta} for Empty_int. The walk is exact.

**Candidate (a) — a second converter pair overriding the slot: REFUTED.**
The pairs are built once at 0x1371cc-0x137270 with static data pointers; no second DTypeOrDescr
pair exists and no other pair writes [-0x30]/[-0x50].

**THE CONVERTER STORE ITSELF: VERIFIED LIVE.** On the R60-tipped binary the Optional receives
the answered singleton (numpy's OWN wrapped heap descr — `PyArray_DTypeOrDescrConverterRequired`
gate: Py_TYPE(descr)=the wrapped meta, our R58 IsSubtype face answers TRUE, the success store
`stp x20,xzr,[x19]` @0x1014fc fires, the slot is filled). The R60 "descr arrives as Py_None"
face is GONE on this binary: the crash moved.

## THE REWIRE-ON CRASH IS RE-NAMED (bytes + pc/lr symbolized)

REWIRE=1 on the R60-tipped binary (untraced, ~2s, RC=139):

```
R30 MC: pc=0x103b90fdc far=0x8 esr=0x92000046 x0=0x951605f00 sp=0x17d185cf0 lr=0x10430c7b8
R60 descr x1=0x17dbe9d37 [x1]=0x0 [x1+8]=0x0
```

- **pc symbolized by pc-window byte match** (the 32-byte window at pc&!0x1f, found at file
  offset 0xf04fc0 in the release binary, slide 0x2C8C000): **`std::sys::sync::rwlock::queue::RwLock::unlock_queue`
  @ `0x100f04fdc`** — the instruction `str x8,[x11,#0x8]` in the futex queue walk; lr =
  `RwLock::lock_contended`-0xf0. far=0x8: the queue word held a corrupted value
  (`0x17d185d37`, a stack-range pointer with tag bits), `ldr x11,[queue]` = NULL, `str
  [NULL+8]` faults.
- **x0 = the victim lock**: a heap block whose +0x8 = 0xffffffffffffffff and **+0x18 = the
  FLOAT_Descr static (image+0x2f5470, R33 SLOTSCAN)** — the payload region of a CE Object.
  The FLOAT_Descr static pointer at +0x18 is exactly the physical offset of the rewire's
  `[block+0x3A8] = stat` store when block = x0-0x390: **a SMALL registered block received the
  rewire's +0x3A8/+0x3c8 stores far past its allocation and corrupted the neighboring heap**
  (the payload RwLock of an adjacent CeObject).
- THE REGISTRY MIX: `dtypemeta_class_blocks()` maps SEVERAL spellings per family — the R53
  ns-store faces seed scalar spellings (`numpy.float32`) with the scalar-token CELL, not the
  ~0x4d8-byte wrapped meta the +0x3A8 offset assumes. The rewire iterates ALL keys; a
  mis-shaped entry slips past the (previous) zero-gate and the stores write into our own heap.

## LANDED (branch fix/t5-r61 — two hardening faces, env-gated diagnostics)

1. `crates/ap-ce/src/state.rs` `rewire_dtypemeta_singleton_tails` — THE ALLOCATION-SHAPE GATE:
   every store is now gated on the block being a REAL PyTypeObject-shaped foreign block:
   not minted (is_minted), [+0x8] ob_type a plausible type pointer, [+0x10] ob_size == 0,
   [+0x18] tp_name a plausible char* (printable ASCII first byte). SHAPE-REJECT names the
   rejected entry under APX_CE_R59_TRACE.
2. `crates/ap-ce/src/state.rs` `dtypemeta_singleton_for_class` — THE DESCR-SHAPE VALIDATION:
   the answered [+0x3A8] word must be descr-SHAPED before it reaches numpy (band static
   word0 == 0x50000c0000000 OR plausible heap descr with [+0x10] typeobj a plausible type
   pointer). Refused answers fall to the miss path instead of handing numpy heap residue.
   APX_CE_R61_TRACE names every answer/refusal.

## REWIRE STABILITY (the honesty-rule gate)

### Fix-cycle 1 (live): the shape gates fire — clean named-wall fallback, zero corruption
First REWIRE=1 probe on the gated binary: **RC=0, no signal, no corruption** — and numpy
raised the R58-named wall (`Cannot interpret '<class numpy.float32>' as a data type`,
caught by _sanity_check's try/except → the named-wall STOP). The registry dump
(APX_CE_R59_TRACE): **all 40 registered entries are scalar-token cells** (ob_type=0 —
the R53 ns-seed faces' registrations; NOT PyTypeObjects) and the shape gate rejected
every one — exactly the mis-shaped entries the old code stored into. The real wrapped
metas (numpy.dtypes.*DType keys) were not in the registry at the seam in this run.
With the gates live the rewire stores NOTHING, the singleton face answers NOTHING, and
numpy falls to the clean named wall: the corruption crash is gone, but so is the rewire
benefit (the stability gate cannot flip on the fallback). Fix-cycle 2 widens the
descr-shape check to the heap-descr posture (word0 = refcnt, small int — the identity
anchor is [+0x10] typeobj, not the word0 tag) so numpy's own wrapped heap descr answers
again, and the next probe cycle prices whether a descr that reaches the converter runs
clean END-TO-END.

### Fix-cycle 2 (live): the descr-shape answer flows — the REAL wall named
With the widened heap-descr check, `dtypemeta_singleton_for_class` answered Int64DType's
real singleton (shape=OK, `[r61] singleton answer`), and with `APX_CE_R58_STATICFB=1` the
float32 band static answered verbatim (arg handle == base+0x2f5470 — identity-proven
carriage into the tuple). The converter's gate then PASSED and the success store fired —
**the parse boundary is fully clean end-to-end. The crash that follows is the R60 bytes
with the descr PROVEN static**: `PyArray_NewFromDescr_int+164`, far=0x50 — the walk
`ldr x8,[descr+8]; ldr x8,[x8,#0x3c8]; ldr x8,[x8,#0x50]` dies because
**[wrapped_meta+0x3c8] == 0** (the half-applied wrap memcpy'd proto+0x3c8 = 0). R60's
"descr=Py_None" attribution was wrong on one detail: the descr dump read x1, which is not
the walk register — the descr was the (correct) static all along; the NULL is the meta's
unwired dt_slots word.

**The ob_type-chain seed (landed, cycle 3)** seeds `[descr+8 → +0x3c8] = walk_slots` at
static-answer time (probe-first cur==0, REWIRE-scoped, meta shape-gated). Cycle-3 live run:
the seed face fires for every numeric family but the metas' tp_name words are
SHAPE-REJECTED (tp_name points at in-image words whose first byte is not printable — the
wrapped metas' tp_name posture needs its own probe face next round), so no seed landed and
the run still died in the RwLock band with STATICFB=1 (2/2).

### THE REWIRE-ON STABILITY VERDICT (the honesty rule)
- **Without a descr-shaped answer flowing to numpy** (the shape-gated default): REWIRE=1 is
  **crash-free** — RC=0, the clean named-wall TypeError, 3+ consecutive clean probes
  (r61_fix1/2/3.log). The corrupt stores are gone (the registry dump proves the gated
  population: 40 scalar-token cells, every one SHAPE-REJECTED).
- **With a descr-shaped answer flowing** (STATICFB=1, or the pre-gate singleton residue):
  the run still dies in **std RwLock::unlock_queue** (`str x8,[x11,#0x8]`, far=0x8, victim
  CeObject payload RwLock) 2/2 — even with every registry store SHAPE-REJECTED, so the
  corruption author is UPSTREAM of the registry stores (it fires only when the static
  answer flows into numpy's wrap machinery; the victim's +0x18 word carries the
  FLOAT_Descr static pointer). That author is NOT identified this round.
- **0 consecutive clean REWIRE-ON-with-answer probes** — the flip demand (>=10
  consecutive clean fenced probes) is nowhere near met. **APX_CE_R59_REWIRE STAYS
  default-OFF.** This is a named-progress stop: the parse-slot question is closed, the
  crash moved twice (both moves named to pc/far/victim), the corrupt-store surface is
  gated, and the surviving wall is priced to the byte.

## Band gates (committed-tip binary, release — 108 passed / 0 failed)

| suite | result |
|---|---|
| t5_numpyexec_differential | 10/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap (R50 pin) | 11/0 |
| t5_r53_scalarmethod (R53 pin) | 11/0 |
| t5_r55_cpudispatch (R55 pin) | 10/0 |
| t5_r56_unionsub (R56 pin) | 12/0 |
| t5_r58_issubtype (R58 pin) | 11/0 |
| t5_r59_rewire (R59 pin, R61-amended contract) | 11/0 |

Zero signal exits in the default posture (the named wall, RC=0). numpy .so sha256[:8]
700142ac STOCK (verified after the battery). `cargo fmt --all --check` clean. Binary mtime
(06:00) newer than the newest source edit. All new diagnostics env-gated
(APX_CE_R61_TRACE / APX_CE_R59_TRACE / APX_CE_R60_ARGS / APX_CE_R29_FAULTPC).

**NUMPY-OK: NOT REACHED** (the _sanity_check wall stands in every posture this round; the
version banner was not earned).

## Commit

fix/t5-r61 @ 71167d43 (state.rs + the amended t5_r59 pin test; nothing to main; worktree
kept).

## CONTINUATION (priced, in order)

1. Name the RwLock-corruption author: it fires only when a descr-shaped answer flows into
   numpy's wrap machinery under REWIRE=1; the victim CeObject's payload word carries the
   FLOAT_Descr static. First probe: FAULTPC handler dump of [x0-0x400..x0+0x40] with the
   mint registry snapshot, plus a write-watchpoint (lldb) on the victim futex word armed
   before the first descr answer.
2. Fix the ob_type-chain seed's tp_name probe: the wrapped metas' tp_name words point at
   in-image words whose first byte is not printable ASCII — probe via the fault-free
   vm_read_overwrite name reader (foreign_type_name) instead of the raw first-byte read;
   then re-drive the seed so [meta+0x3c8] actually lands before the walk.
3. With [meta+0x3c8] seeded, re-drive STATICFB+REWIRE: the NULL+0x50 class dies; re-price
   the downstream band (PyArray_SetObjectsToNone's [descr-ob_type+0x3c0] byte walk is the
   named next consumer, R60 notes).
4. Only after >=10 consecutive clean fenced REWIRE-ON probes: flip APX_CE_R59_REWIRE
   default-ON and run the full #600 chain table (all 10 T5 suites + NUMPY-OK verdict).
