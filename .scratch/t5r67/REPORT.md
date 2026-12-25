# T5 R67 (gh #600) — the RwLock-band crash NAMED: not corruption — single-thread RwLock self-contention in the descr-copy flow

STATUS: **NAMED-AUTHOR PROGRESS STOP** (the honesty-rule-valid deliverable).
0 consecutive clean all-faces-ON probes; **GATE NOT FLIPPED**; **NUMPY-OK
NOT REACHED**; all faces stay default-OFF. No production code was changed —
nothing to flip — so the round lands **probe + diagnosis only** (committed on
fix/t5-r67; nothing to main).

- Worktree: /Volumes/tmp/apwt/t5r67 (origin/main @ **3c942da8**, tip >= R66
  verified; branch fix/t5-r67, parent verified)
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r67 (fresh, absolute)
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7)
- Probe venv: /Users/caimlas/.venv (numpy 2.4.3), `_multiarray_umath…so`
  sha256[:8] **700142ac STOCK** re-verified after all probing.
- Env discipline: every fenced run below used a scrubbed APX_CE_* env except
  the deliberately-set faces.

## 1. Reproduction (fresh binary, mtime > newest source)

| posture | result |
|---|---|
| default (scrubbed env) | clean named-wall TypeError `Cannot interpret '<class '__main__.numpy.float32'>' as a data type`, RC=1, **zero signal**, PEAK 13.4 MB (2 fenced runs, one trace-noise orphan cleaned up) |
| all-faces-ON (R66 both + REWIRE + R62 + R65 + R63-WRITABLE), FAULTPC | **deterministic crash** — two distinct named stops, see below |
| all-faces-ON + STATICFB (=1) | same two stops, alternating by trace set |
| all-faces-ON + STATICFB + R60_ARGS | the converter **provably answers** — arg1 = `numpy.float32` → handle = the writable descr **copy** verbatim |

The R66 "converter past its gate" state is confirmed and STABLE: the descr
that flows is the R63 writable per-family copy (`[r63] singleton-answer
WRITABLE COPY name="numpy.float32" stat=… copy=0x…700`), not the static band
word.

## 2. THE AUTHOR NAMED (byte ground truth, stock .so + our binary)

**Stop A — the array_empty band, descr arrives as Py_None** (runs where the
singleton answer crosses BEFORE the copy is memoized, e.g.
r67_allfaces_faultpc/r67_sf2/sf5):

- pc = `PyArray_NewFromDescr_int+0xa4` (file 0xede8c, nm + otool -tV
  first-hand; pc-window word-decode exact: `ldr x8,[x22,#8];
  ldr x8,[x8,#0x3c8]; ldr x8,[x8,#0x50]; cbz x8`), far=**0x50**, x1 =
  `__Py_NoneStruct` (low-12 0x9d8, [x1]=0x7fffffffffffffff).
- **This run never queried the converter faces at all** — zero
  `[r58]/[r62]` trace lines and no descr-flow before the fault: the class
  token round-tripped as the OPAQUE token (the pre-staticfb posture), the
  dtype slot kept its pre-filled Py_None, Empty walked None. The R58/R62/R65
  answer faces are all b-gated (b == TypeFull/PADTMeta/type-cell) and never
  fired.
- Mechanism: **the all-faces set without STATICFB does NOT answer the
  descr** — the copy face (R63) only fires under the registry singleton arm
  when the name is registered AND memoized per family; on a fresh process the
  FIRST `_sanity_check` empty() call reaches the converter before any face
  answers, and the R60 Py_None wall is still there. R66's "converter got
  PAST its gate" observation holds only for runs where the copy had already
  been minted by an earlier crossing.

**Stop B — the RwLock band, WITH a descr copy flowing** (runs with
STATICFB=1 or with the copy already memoized: r67_sf3/sf4/sf6, 3/3):

- pc = `std::sys::sync::rwlock::queue::RwLock::unlock_queue+0x48` in OUR
  binary (pc-window byte-match against the committed binary, slide solved
  per run; lr = `RwLock::lock_contended+0xec`), far=**0x8**, esr=0x92000046.
- The machine decode (per-run GPR + pc-window):
  `ldr x8,[x10,#0x10]; cbnz; mov x8,x11; ldr x11,[x11]; str x8,[x11,#0x8]`
  — x11 = the queue NODE (a **stack** address, sp+0x40 in the GPR dump,
  w8=w10=w21=0x17ba72b70 = sp+0x40), `[x11]` = the node's `prev`/`next`
  link = **0 (None)**, and the backlink store goes to NULL+0x8.
- The state word of the locked RwLock (x0+0x0 read at fault) =
  `0x17ba72b77` = **node | QUEUED|LOCKED|QUEUE_LOCKED (0x7)** — per
  rustc 1.100.1 std `sys/sync/rwlock/queue.rs` this is a **healthy, LEGIT
  std wait-queue state**, NOT corrupted memory: in std's futex RwLock the
  queued node lives ON THE CONTENDING THREAD'S STACK by design.
- **THE "R61/R63 CORRUPTED QUEUE WORD" READING IS OVERTURNED**: the
  `stack-pointer|tag` word those rounds named as corruption is std's own
  queued-node encoding. Nothing foreign ever wrote garbage into the lock.
- **WHO the victim is**: the faulting RwLock is a **minted CeObject
  PayloadSlot in the CURRENT empty() call's argument-mint cluster** — the
  payload words read at the fault are the arg handles themselves:
  `[x0+0x18]` = `0x973113200` = **arg1 = the writable descr COPY handle
  VERBATIM** (R60_ARGS printed the same value as the arg1 handle),
  `[x0+0x10]` = a mint in the arg0/shape cluster, `[x0+0x8]` = 0xff…ff.
  I.e. the victim is the args-carrying CeObject (the Tuple-payload twin the
  R60 macro-parity face mint carries) whose payload Vec holds the descr
  copy. The GPR state-word decode is cross-run-stable (sf4: w0=0xa72584600,
  state 0x17db0ab77 = node 0x17db0ab70|7; sf6 identical modulo slide).
- **THE MECHANISM (named)**: single-thread **RwLock self-contention**. An
  outer ce-bridge/conversion frame holds (or holds-and-re-enters) the
  payload lock of the args-carrying CeObject while numpy's empty() parse —
  now holding our descr copy — re-enters our exports (the a/b IsSubtype
  queries in the trace are the re-entry), the nested access fails
  try_lock, `lock_contended` queues THIS thread's stack node on the ALREADY
  LOCKED lock, and `unlock_queue` (first-queued ⇒ queue-locked eager
  unlock) walks the one-node queue and faults storing the eager backlink
  through the node's null `prev` link. The two STOP-A/STOP-B faces are
  mutually exclusive per run and both sit in the same empty() call —
  **whichever posture the arg crossing takes first, the run dies in the
  same band**, which is why the crash alternated by trace set across
  rounds.
- The exact OUTER frame that holds the lock was the one word this round
  could not pin (the FAULTPC handler does not dump [x0-0x10..x0-0x8] = the
  victim CeObject's refcnt/ob_type, nor classify x0-0x10 against the mint
  registry — a one-line extension, priced below). The mechanism class is
  the skill's documented lock-discipline anti-pattern: **a lock guard held
  across a call that re-enters the same lock** — the same family as the
  gc-collect-in-`__del__` self-deadlock and the release-only guard-sinking
  hazard in the landed lessons.

## 3. THE FIX, PRICED (next round's first probe, in order)

1. **Extend the FAULTPC handler by ~10 lines**: classify `x0-0x10` against
   `mint_snapshot_classify` and dump `[x0-0x20..x0-0x8]`. That names the
   victim CeObject's mint tag (`r60_pytuple_block` vs `new_handle` vs
   other) in ONE run and resolves the last open word. No rebuild-risk.
2. **Find the outer holder**: sweep the `call_ce_module_fn` → `empty`
   argument-packing path for a `payload.borrow()`/`RwLock` guard alive
   across the C call (grep-anchored candidates: the bridge's arg conversion
   + `ce_newref` window, and the R61 "borrow-held-then-mutated" retry arm).
   Fix shape per the landed lesson: copy the guarded value out inside an
   explicit inner block so the drop point is structural in both profiles.
3. Only after a fix A/Bs clean (>=10 consecutive fenced all-faces-ON
   probes, `STATICFB` included in the face set — it is required to answer
   the descr on a fresh process): flip the gates default-ON and run the
   full #600 chain.

## 4. Band gates (this tip, release, SERIALIZED — r67_battery.log)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap_differential | 11/0 |
| t5_r53_scalarmethod_differential | 11/0 |
| t5_r55_cpudispatch_differential | 10/0 |
| t5_r56_unionsub_differential | 12/0 |
| t5_r58_issubtype_differential | 11/0 |
| t5_r59_rewire_differential | 11/0 |

**108 passed / 0 failed**, strictly one suite at a time. Default posture:
clean named wall, zero signal. .so stock 700142ac re-verified post-probing.

## 5. HONESTY RULE (final)

- Consecutive clean all-faces-ON probes: **0** (Stop A 2/2 runs, Stop B
  3/3 runs — deterministic in each posture, both fatal).
- No gate flipped: APX_CE_R59_REWIRE, R62_METACLASS, R63_WRITABLE_DESCR,
  R65_METACLASS_TYPE, R66_WRAPPROTO_BASEMRO, R66_PROPER_MRO all stay
  default-OFF (the binary is unchanged from main — nothing to flip).
- NUMPY-OK: not reached. dtypes band: unchanged posture.

## 6. Round log (append-only)

- t0 worktree /Volumes/tmp/apwt/t5r67 @ 3c942da8; release build 1m59s.
- t1 default posture fenced: clean TypeError RC=1, 2/2.
- t2 all-faces-ON (no STATICFB) FAULTPC+traces: Stop A (far=0x50,
  descr=Py_None) — reproduced in sf2/sf5 runs; **finding: without STATICFB
  no descr answer face fires at all on a fresh process** (0 [r58]/[r62]
  trace lines).
- t3 all-faces-ON + STATICFB + traces: Stop B (RwLock::unlock_queue+0x48,
  far=0x8) with the copy flowing (`[r63] writable-descr copy minted`
  + `singleton-answer WRITABLE COPY name="numpy.float32"` lines live).
- t4 pc-window + lr symbolized against the binary: unlock_queue+0x48 /
  lock_contended+0xec; rustc 1.100.1 std queue.rs source read first-hand —
  the "corrupted queue word" is std's legit stack-node encoding. Stop-B
  decoded.
- t5 R60_ARGS run: arg1 = the descr copy handle verbatim = `[x0+0x18]` at
  the fault → victim = the args-carrying CeObject payload.
- t6 battery launched serialized on this tip → 108/0 green (10/10 suites,
  zero flakes; log `.scratch/r67_battery.log`). .so stock re-verified.

## 7. Commit

fix/t5-r67 @ **5ba6bea0** (parent origin/main 3c942da8 verified; probe +
report + raw crash logs under .scratch/t5r67/ per the R66 convention; no
product-code change — the round's deliverable is the named author + the
priced fix). Nothing to main.
