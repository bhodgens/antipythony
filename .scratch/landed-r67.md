# R67 landed - the RwLock crash RE-ATTRIBUTED: self-contention, not corruption (2026-12-25, main @ 40d540c3)

Landed 40d540c3 (diagnostics + probes only; no product-code change, so
nothing to flip). Push verified.

**The R61/R63 "corrupted queue word" reading is OVERTURNED.** The leaf
read rustc 1.100.1's std rwlock/queue.rs first-hand: the queued node
lives on the contending thread's STACK by design, and the "corrupted"
state word 0x...b77 = node|QUEUED|LOCKED|QUEUE_LOCKED is a HEALTHY std
wait-queue encoding. The fault is an eager-backlink store through a null
node link (far=0x8) in the one-node queue of a SELF-CONTENDED lock -
pc RwLock::unlock_queue+0x48, lr lock_contended+0xec (pc-window
byte-match on our binary, slide solved per run).

**The victim is named**: the minted CeObject PayloadSlot whose payload
words are the CURRENT empty() call's arg handles - [x0+0x18] = arg1 =
the R63 writable descr COPY handle VERBATIM (APX_CE_R60_ARGS
cross-proof). The outer lock holder is the one unpinned word (priced:
classify x0-0x10 against the mint registry in the FAULTPC handler - one
run).

**Two deterministic all-faces-ON stops now exist** (was one
"intermittent" crash):
- STOP A (no STATICFB): the converter never queries our faces on a fresh
  process - the class token round-trips as the opaque token, the dtype
  slot keeps Py_None, NewFromDescr_int walks NULL+0x50. R66's
  converter-past-gate holds only when the R63 writable copy is already
  memoized.
- STOP B (STATICFB=1 or copy memoized, 3/3 deterministic): the RwLock
  self-contention fault above.

Gates: battery 108/0 serialized zero-flake, fmt-clean, .so stock,
default posture unchanged. Cleanup: branch/worktree/target reclaimed.

## R68 priced (the fix round)
1. One-line FAULTPC extension: classify the victim CeObject's mint tag
   (names the outer lock holder in one run).
2. Sweep call_ce_module_fn->empty arg packing for a payload guard alive
   across the C call - the R61 borrow-held-then-re-entered class; fix
   shape = copy-out inside an explicit inner block (structural drop
   point, release-safe).
3. A/B to >=10 consecutive clean fenced all-faces-ON probes; on proof:
   flip all gates default-ON; run the FULL #600 chain (10 suites +
   NUMPY-OK verdict with the version banner).
