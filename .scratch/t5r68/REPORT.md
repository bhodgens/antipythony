# T5 R68 (gh #600) — the fix round

STATUS: **HOLDER NAMED + STOP-B AUTHOR FIXED (A/B-proven) — PROGRESS STOP**.
0 consecutive clean all-faces-ON probes; **GATE NOT FLIPPED**; **NUMPY-OK
NOT REACHED**; all faces stay default-OFF. Committed on **fix/t5-r68**
@ **2151dc36** (round commit; tip cf5ee49e carries the report-sha
correction; parent origin/main 40d540c3 verified); nothing to main.

- Worktree: /Volumes/tmp/apwt/t5r68 (origin/main @ 40d540c3, tip verified)
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r68 (fresh, absolute; 21G free)
- Oracle: /opt/homebrew/bin/python3.14; probe venv numpy 2.4.3,
  `_multiarray_umath…so` sha256[:8] **700142ac STOCK** re-verified.
- Every fenced run used a scrubbed env (env -i); the deliberate face set
  per run is named in the log below.

## THE HOLDER (byte ground truth, one run)

The priced FAULTPC extension landed (`R68 VICTIM` line: x0-0x10 ->
mint_origin_of + words[0..6], all fault-free) and named it in ONE run:

    victim=0x9c7e1bca0 mint=UNREGISTERED origin=Some("pytuple_block_pack")
    words[0..6]: 1 104c482c8(PyTuple_Type cell) 17dba2b67(state) ffffffffffffffff 0 0

The victim is the **RAW macro-parity args tuple** (`mint_pytuple_block`,
tag `pytuple_block_pack`) minted by `args_to_handle` for the CURRENT
`empty()` call — arg1 = the R63 writable descr copy handle verbatim (R67).
A new trace-gated contention backtrace in `PayloadSlot::borrow`
(APX_SLOT_TRACE) then named the borrow SITE exactly:

    [SLOT] read-CONTENDED addr=0x9407e2ae0(=victim+0x10)
      1: <ap_ce::state::PayloadSlot>::borrow
      2: ap_run::ce_bridge::call_ce_module_fn
      3: ap_run::builtins_modules::call_native ...

**THE R67 "outer holder" RESOLVED**: not a long-lived guard held across
the C call — `call_ce_module_fn`'s own R60 DIAGNOSTIC arm
(ce_bridge.rs:3364) took `payload.borrow()` directly on args_h, a RAW
pytuple BLOCK whose +0x10 word is `ob_size` (=2). ob_size=2 DECODES as
std's WRITE-LOCKED futex state → try_read fails → `lock_contended`
queues this thread's stack node → `unlock_queue`'s one-node eager
backlink walk faults (far=0x8) — the exact R67 Stop-B bytes. Every R67
Stop-B run carried R60_ARGS=1: the diagnostic was the constant factor.

## THE FIX (A/B-proven)

1. The R60 diagnostic now routes through the block-gated
   `tuple_payload_handles` (the gh #100 descfunc lesson shape).
2. Lock-discipline sweep, same class: `to_value_impl` copy-out inner
   block (payload guard dropped before re-entrant `to_value(item)`);
   `exports_method_mem::method_part` copy-out (guard held across
   from_value re-entry).
3. Diagnostics: the R68 VICTIM classifier; hits-only compaction of the
   R33 x0-tail/w15/21/22 + STACKSCAN + R34 FRAMECHAIN handler dumps (the
   fence's `tail -40` stderr window was pushing the crash lines out of
   every captured run — the R30 MC / R68 VICTIM lines are now always in
   the window).

A/B: Stop B was 3/3 pre-fix (ab1..ab3, same victim + pc
unlock_queue+0x48/lock_contended+0xec atos-symbolized) → **0/4
post-fix** (zero CONTENDED lines, zero RwLock faults in any posture).

## THE ONE REMAINING WALL (R69 priced)

The all-faces-ON chain now deterministically reaches **STOP A only**
(far=0x50, NewFromDescr_int None-descr walk). fx3 proves the R63
writable copy fires and is answered ([r63] singleton-answer WRITABLE
COPY numpy.float32, [r58fv] singleton HIT — twice), but a cold first
crossing still leaves the dtype slot Py_None. R67's "two mutually
exclusive stops" COLLAPSED to one. R69: answer the memoized copy on the
OPAQUE-token path too (or consult the family->copy map in the converter
band) so every fresh-process crossing is warm before numpy's converter
queries.

## Band gates (this tip, release, SERIALIZED)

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

**108 passed / 0 failed**, zero flakes. fmt --all --check clean.
Default posture: clean named-wall TypeError RC=1, zero signal, PEAK
7.5 MB. /Volumes/tmp 21G free — nothing reclaimed.

## Round log (append-only)

- t0 worktree created.
- t1 release build (fix branch, R68 edits: FAULTPC victim classification + to_value copy-out).
- t2 sf4..sf6 fenced all-faces-ON probes (R59+R62+R63W+R65+R66x2+STATICFB, FAULTPC, R60_ARGS):
  rc=139, STOP B (RwLock band). **THE OUTER HOLDER NAMED** (sf6, R68 VICTIM line):
  victim CeObject origin = `pytuple_block_pack` — the macro-parity args TUPLE
  minted by `args_to_handle` for the CURRENT empty() call (arg1 =
  numpy.float32 -> the R63 writable descr copy handle, verbatim R67).
  words[0..6] = [1, PyTuple_Type cell, 0x...b67 state word, 0xffffffffffffffff
  header, 0, 0] — the state word IS the self-contended std wait-queue
  encoding (stack node |0x7) at the CeObject's +0x10 PayloadSlot.
- t3 holder mechanism: a payload read guard on the args-carrying tuple
  CeObject alive across the C empty() call; the parse re-enters a payload
  access on the SAME slot -> lock_contended -> unlock_queue fault. Fix
  candidate #1 landed: to_value_impl copy-out inner block (the Tuple/List
  arms held the guard across re-entrant to_value(item) — the bridge-side
  half of the class). Probe A/B continues.
- t4 ab1..ab3 (copy-out in, R60_ARGS on): rc=139 3/3, SAME victim +
  origin=pytuple_block_pack, pc still RwLock::unlock_queue+0x48 /
  lock_contended+0xec (atos, slide solved per run). The to_value copy-out
  alone does NOT clear Stop B — the outer holder is a DIRECT
  PayloadSlot::borrow on the RAW pytuple block.
- t5 SLOT-TRACE A/B (APX_SLOT_TRACE + a new trace-gated contention
  backtrace in PayloadSlot::borrow): the contended read names the borrow
  site EXACTLY — `<PayloadSlot>::borrow` called directly from
  **call_ce_module_fn** (bt frames: borrow <- call_ce_module_fn <-
  builtins_modules::call_native <- interp::call_value...). Source sweep:
  ce_bridge.rs:3364 = the R60 DIAGNOSTIC arm —
  `(&*args_h).payload.borrow()` on args_h = THE RAW macro-parity pytuple
  BLOCK (mint_pytuple_block, NOT a CeObject): its +0x10 word is ob_size
  (=2), which decodes as std's WRITE-LOCKED futex state; the try_read
  fails, lock_contended queues this thread's stack node, unlock_queue
  walks the one-node queue and faults (far=0x8). THE R67 "outer holder"
  RESOLVED: not a long-lived guard across the C call at all — the
  diagnostic read itself takes the bogus lock INSIDE call_ce_module_fn
  and the fault is immediate. (The R67 runs all carried R60_ARGS=1 in
  the Stop-B posture — the diagnostic was the constant factor.)
- t6 FIX: the R60 diagnostic now routes through the block-gated
  `tuple_payload_handles` (the gh #100 descfunc lesson, same shape).
  Also landed (same lock-discipline sweep): to_value_impl copy-out inner
  block (guard dropped before re-entrant to_value(item)), and the
  exports_method_mem method_part copy-out (payload guard held across
  from_value re-entry). Plus the FAULTPC R68 VICTIM classifier
  (x0-0x10 -> mint_origin_of + word dump) and hits-only compaction of
  the R33/R34 handler scans (the fence's 40-line stderr window was
  pushing the crash lines out of every captured run).
- t7 A/B AFTER the fix (fx1/fx2, R60_ARGS on, 2/2): **Stop B is GONE**
  (zero CONTENDED lines, zero RwLock faults) — the run now deterministically
  reaches STOP A (far=0x50, the NewFromDescr None-descr walk) instead.
  fx3 (traces on): the R63 writable copy DOES fire and is answered
  ([r63] singleton-answer WRITABLE COPY numpy.float32 x2, [r58fv]
  singleton HIT x2) — but the FIRST cold crossing of a family (or the
  parse-band ordering R67 named) still leaves the dtype slot Py_None on
  a fresh process: the R60 warm does not cover every crossing. Stop B
  eliminated; Stop A is now the ONLY wall. The R67 'two mutually
  exclusive stops' collapse to one.
- t8 HONESTY-RULE VERDICT: 0 consecutive clean all-faces-ON probes
  (Stop A rc=139, deterministic). **GATE NOT FLIPPED.** NUMPY-OK not
  reached. All faces stay default-OFF (env-gated). The round's
  deliverables: the holder NAMED byte-exact (pytuple_block_pack raw
  block + the direct borrow site in call_ce_module_fn), the Stop-B
  crash author FIXED (A/B proven: Stop B 3/3 -> 0/4 after the fix),
  Stop A isolated as the single remaining wall for R69 (priced: make
  every first-crossing family answer the memoized copy BEFORE numpy's
  converter queries — e.g. the from_value singleton-answer must fire on
  the OPAQUE-token path too, or the converter must consult the
  family->copy map directly).
- t9 battery: 10 T5 suites SERIALIZED on this tip: 11+11+10+10+11+
  11+10+12+11+11 = **108 passed / 0 failed**, zero flakes. fmt --all
  --check clean. numpy .so stock **700142ac** re-verified. Default
  posture: clean named-wall TypeError RC=1, zero signal, PEAK 7.5 MB.
  /Volumes/tmp 21G free (no reclaim needed).
