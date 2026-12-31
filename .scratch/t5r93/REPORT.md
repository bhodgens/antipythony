# T5 R93 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R93 (name the GC-collector wedge: edges_of -> PyList::is_unboxed under
  collect_gen_inner in the advancing all-faces-ON + 0xe + R92-mirror posture;
  fix behind A/B proof; drive the probe toward NUMPY-OK).
- Base: origin/main ba715908 (R92). Worktree /Volumes/tmp/apwt/t5r93,
  branch fix/t5-r93, target dir /Volumes/tmp/aptarget/t5r93 (fresh, 61G free).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7); venv numpy 2.4.3, stock .so
  700142ac (re-verify at probe time).
- Advancing posture (verbatim from the R92 round's /tmp/r92_faces_fix.sh):
  APX_CE_R59_REWIRE/R62_METACLASS/R63_WRITABLE_DESCR/R65_METACLASS_TYPE/
  R66_WRAPPROTO_BASEMRO/R66_PROPER_MRO/R71_ARRMETHODS/R73_ERRTB/R76_METAFACE/
  R77_PROTOBLOCK/R78_TYPEOBJ/R79_MINTWIRE/R81_DESCRTOKEN/R82_RESULTFLAGS/
  R83_DTF_TWIN/R84_CASTDICT/R85_SHELLTYNUM=1 + APX_CE_R85_TNUM=0xe +
  R86_CASTFN/R87_FTABLE/R88_CASTDICT/R89_TNUMSEED/R90_CFLOAT/R91_NOTE/
  R91_TRACE/R79_FAULTPC/R92_IMPLLOOP/R92_TRACE=1.

## THE WEDGE NAMED FROM SOURCE (2026-12-28, before the live run)

Mechanism hypothesis, then verified against every frame of the R92 sample
stack (`subscript_get -> PyList::from_vec` in the mutator;
`collect_gen_inner -> edges_of -> PyList::is_unboxed` in the collector,
SAME thread):

1. THE MUTATOR HOLD: ap-run/src/methods.rs `subscript_get`'s list-slice arm
   (lines ~714-720) does
   `let items = l.items();` — this TAKES the list's `items` std::sync::Mutex
   guard (a blocking lock, `ItemsRef`) — then computes
   `slice_seq(&items, ...)` and calls `PyList::from_vec(out)` WHILE `items`
   (the guard) is still alive. `PyList::from_vec` ends in `gc_register` ->
   (batch flush) -> flush_pending -> the allocation ladder ->
   collect_gen -> collect_gen_inner -> count/mark -> edges_of.
2. THE COLLECTOR RE-ENTRY: gcmod.rs edges_of's `Value::List(l)` arm calls
   `l.is_unboxed()` FIRST (line ~1000) — which takes `l.items.lock()`
   (value.rs:1071-1076: `self.items.lock()...`) on the SAME list object,
   SAME thread. std Mutex is non-reentrant: the thread blocks on a lock it
   itself holds -> PERMANENT WEDGE (CPU 0.0, RSS frozen — exactly the R92
   B6 sample: edges_of -> PyList::is_unboxed under collect_gen_inner, 33
   min frozen at 394MB).
3. THE INVARIANT VIOLATION: gcmod.rs's OWN doc comment on edges_of (audit
   02.09b L1, lines ~949-959) says: the Obj arm uses try_lock()+SCAN_
   CONTENDED precisely because "a mutator holds per-object locks across
   Python-level work that allocates -> gc_register"; "CONVERTING THESE
   try_lock PROBES TO BLOCKING lock() IS AN INSTANT PROCESS-WIDE DEADLOCK."
   The List arm (is_unboxed + items) and by the same shape the Dict arm
   (`d.foreach` — dict.rs:3140-3143 takes `state.lock()`) and the Set arm
   (`s.foreach_ref` — dict.rs:4569-4570 takes `state.lock()`) all take
   BLOCKING locks where the documented invariant requires try_lock (or a
   lock-free read). The C2 comment ("no user code runs inside the borrows
   ... the held borrow cannot re-enter the collector") is FALSE for the
   list-slice mutator site: the mutator holds the items lock ACROSS an
   allocation (from_vec) that triggers a collection which scans the SAME
   list. The C2 premise only covered GC-scan-side re-entry; the
   mutator-side hold-across-allocation is the hole.
4. R67-CLASS CONFIRMATION: this is the R67 self-contention class exactly —
   a lock taken on both sides of one thread's call graph (mutator holds ->
   collector takes) — but NOT via payload.borrow(); via the list items
   Mutex. The skill's lock-discipline rule ("never hold a Mutex guard
   across another lock acquisition — sweep the repo, it is never alone")
   applies directly.

### Why the R92 mirror posture hit it (and the default import did not)

The mirror posture changes WHAT numpy registers through our PyDict_SetItem
arms; the import reroutes into a shape where (a) a list-slice subscript on
a list whose items lock is held runs (methods.rs:718), (b) the from_vec
mint's flush crosses the batch/ladder threshold so the collect FIRES on
that exact stack, and (c) the young set contains that same list (it is the
slice SOURCE, freshly registered). Any of the three absent -> no wedge
(the default import never both held the lock across the mint AND fired
the ladder on the same stack).

## FIX SHAPE (two-sided, the R67/R68 proven pattern)

- SIDE A (the collector, the load-bearing fix per the 02.09b invariant):
  edges_of's List arm must not BLOCK. is_unboxed() and items() take the
  same lock; replace with try_lock semantics: `l.try_is_unboxed()` +
  `l.try_items()` (new ap-obj API, Mutex::try_lock) — on contention set
  SCAN_CONTENDED and abort the pass EXACTLY like the Obj arm (the pass
  retries at the next threshold; the object is reachable from the live
  frame — the C2 comment's own argument). Same treatment for the Dict arm
  (d.try_foreach) and the Set arm (s.try_foreach_ref) — the sweep rule:
  it is never alone.
- SIDE B (the mutator, the R68 copy-out inner block): the list-slice arm
  must DROP the items guard before from_vec: `let out = { let items =
  l.items(); slice_seq(&items, ...) };` — an explicit inner block so the
  drop point is structural (release-optimizer-proof per the skill rule).

- Status: (appending)


### A/B ARM B FIRST RESULT (fixed binary dd68564b678becac, wedge posture):
### THE WEDGE IS GONE — but the run STILL dies at the pc=0 cast blr

- Run: fence-verified, 4.1s wall (vs R92's 33-min wedge). The GC wedge
  (edges_of -> is_unboxed frozen, 33 min) DID NOT RECUR — the fix works
  for the named wedge. But the import now dies (child rc=139) at the
  SAME cast-crash chain R92's mirror was supposed to have killed:
    [r92] impl loop wire decline: impl=0x7647c4a00 +0x38=0x10e253808
          +0x40=0x10e27509c   (x3)
    [r79] FAULT: signum=11 pc=0x0 far=0x0 esr=0x82000006 x21=0x4 x8=0x0
          lr=0x10e27528c
    FPCHAIN: raw_array_assign_array+0x23c <- PyArray_AssignArray <-
      FromArray <- FromAny_int <- FromAny <- MatrixProduct2 <- array_dot
      <- our call_foreign_tpmethod.
- The mirror DID fire earlier in the run (walk_slots band at fault:
  +0x60=0x764769000 NON-zero — a mirrored impl, registered). But the
  crash chain's GDTS dispatched through a DIFFERENT casting impl
  (impl=0x7647c4a00) whose +0x38/+0x40 pair does NOT match the
  FromSpec defaults (0x10e253808/0x10e27509c vs the expected
  base+0xd8844/base+0xd719c) — the R92 wire declined it 3x, and its
  +0x60 must be 0 -> the same NULL blr.
- KEY NEW FACT vs R92: on THIS build, with the wedge fixed, the
  import runs DEEPER (through the full mirror registration band and
  the [r91trace] cell14 band) before the same-class cast crash. R92's
  B6 never reached this point (it wedged first). The wedge fix is
  REAL and load-bearing; the remaining wall is the R92-era cast
  crash for a second impl population the +0x38/+0x40 gate declines.
- Reading the declined pair: +0x38=0x10e253808 and +0x40=0x10e27509c
  are BOTH inside our own image (lr=0x10e27528c is the crash return
  addr in the same region — 0x10e27509c is 0x1f0 below it). The
  failing impl's get_strided_loop slot points at OUR export code (the
  PyDict_GetItemRef/pydict served seam region), not numpy's
  _npy_default_get_strided_loop. The R92 gate (r38 == base+0xd8844)
  declines our-own-image fn words by design. NEXT (priced): extend
  the R92 wire to accept the (our-served-impl) population — wire
  [impl+0x60] when +0x38/+0x40 point into OUR image (the served impl
  shell class) and +0x60==0, same band-static source, same
  probe-before-STORE. That is a NEW gate arm, A/B'd separately.


### SAMPLED-STACK PROOF (the deliverable item 1, closed): the wedge named
### with 1761/1761-sample frozen ground truth

The wedge-shape probe (200k-element list, 20k list-slice ops through
subscript_get -> from_vec) on the PRE-FIX binary (R92 v6,
/tmp/r92_antipythony f9b5eb0068aa14b3): WEDGED (90s watchdog kill, zero
output). `sample` mid-wedge, 2s, main interpreter thread, ALL 1761
samples in ONE frame chain (0% progress):

    subscript_get +1452
      -> PyList::from_vec +248        (the mint, flush ladder)
        -> collect_gen_guarded +356
          -> collect_gen_inner +1300
            -> edges_of +284
              -> PyList::is_unboxed +32
                -> __ulock_wait       (the non-reentrant Mutex self-block)

This is byte-for-byte the R92 B6 import wedge shape (edges_of ->
is_unboxed under collect_gen_inner, frozen RSS, 0 CPU) — now reproduced
in a tiny deterministic probe and named to the exact frames.

### THE FIX (committed shape) + A/B PROOF (closed)

- SIDE A (collector): ap-gc gcmod.rs edges_of — List arm now
  try_is_unboxed()/try_items(); Dict arm try_foreach(); Set/Frozen arm
  try_foreach_ref(); Obj arm's attrs + dunders inner-dict walks also
  try_foreach (the cell try_lock never covered the dict's own state
  Mutex); seed_root_dict's root-dict walk try_foreach. Contention (or a
  poisoned guard) sets SCAN_CONTENDED and aborts the pass — the pass
  retries at the next threshold; the contended object is reachable from
  the live frame (the Obj arm's own conservative argument, extended to
  the container arms). New ap-obj APIs: PyList::try_is_unboxed,
  PyList::try_items, PyDict::try_foreach, PySet::try_foreach_ref (all
  Mutex::try_lock; failed lock = contention; the scan never mutates so
  poisoning recovery is not needed).
- SIDE B (mutator): ap-run methods.rs subscript_get's list-slice arm —
  the items guard now drops inside an explicit inner block BEFORE
  PyList::from_vec (the R68 copy-out structural-drop pattern).
- A/B (the wedge probe above, fenced, same host):
    PRE-FIX (v6): WATCHDOG kill at 90s, zero output, 1761/1761 samples
      frozen in edges_of -> is_unboxed -> __ulock_wait. 1/1 (plus the
      R92 B6 33-min import wedge = the same class).
    POST-FIX (r93 dd68564b678becac): WEDGE-PROBE-DONE 199990000, rc=0,
      18.3s, PEAK_RSS 1.98GB. 1/1.
- IMPORT-LEVEL A/B: the wedge posture (all faces + 0xe + mirror) on the
  fixed binary runs 2.1s to a DEEPER point than R92's 33-min wedge: the
  mirror registers, the cast-fn window wires, and the import dies at the
  R92-era pc=0 cast blr on a SECOND impl population — named below. The
  wedge no longer gates the probe.


### THE NEW WALL (post-wedge, exact bytes): the R92 pc=0 blr on a SECOND
### declined impl population

- Posture: all faces ON + 0xe + R92-mirror + R79_FAULTPC on the FIXED
  binary (r93 dd68564b678becac). Run: 2.1s, child rc=139:
    [r92] impl loop wire decline: impl=0xa77f96800 +0x38=0x10f27f808
          +0x40=0x10f2a109c     (3x)
    [r79] FAULT: signum=11 pc=0x0 far=0x0 esr=0x82000006 x21=0x4 x8=0x0
          lr=0x10f2a128c
    FPCHAIN: raw_array_assign_array+0x23c <- PyArray_AssignArray <-
      FromArray <- FromAny_int <- FromAny <- MatrixProduct2 <-
      array_dot <- call_foreign_tpmethod (the R92 chain, unchanged).
- The DECLINED IMPL decoded (base = lr - 0xd9b04 = 0x10f1c7788):
    +0x38 - base = 0xb8080 = inside _ubyte_rshift (0xb7fcc, +0xb4) —
      a scalar ufunc INNER-LOOP fn, not the FromSpec
      _default_resolve_descriptors default.
    +0x40 - base = 0xd9914 = _raw_array_assign_array+0x48 — the
      assignment machinery itself, not _npy_default_get_strided_loop.
  So the failing GDTS dispatch this time reaches a NUMPY-INTERNAL
  ArrayMethod/ufunc-descr product (mint-origin: numpy's own allocation,
  x0 dump reads "numpy.dtype type..." string words) whose slot layout
  DIFFERS from the FromSpec layout the R92 gate assumes — the gate
  declines it 3x, its loop-fn word stays 0, and the caller blrs NULL.
- Also new: walk_slots band at fault reads +0x60=0xa77f7a700 (the
  mirror's registered impl — NON-zero; the R92 registration mirror
  DID fire) and +0x68=0xa84247e40 (the casting dict). The same-dtype
  shortcut read a DIFFERENT meta's +0x60 chain (x0/x1 dumps: two
  distinct numpy-minted blocks), so the mirror's ONE walk_slots wire
  does not cover this meta population.
- NO duplicate-add guard raise (the R92 B5 hazard did not re-fire).
- R94 PRICED: (1) decode the ArrayMethod/ufunc-descr slot layout at
  [impl+0x38]/[+0x40]/[+0x60] for the ufunc-inner product class (the
  FromSpec disasm does not apply); (2) extend the wire gate to accept
  provably-numpy-internal ArrayMethod products (plausible in-image fn
  words in the ufunc band), wire +0x60 from the matched band source,
  probe-before-STORE; (3) re-run the wedge posture — with the wedge
  fixed the cast-band iteration loop is now 2s/run, 100x faster than
  R92's 33-min wedge cycle.

### CROSS-CHECK against the do-not-reland ledger

- NO ledger entry touched: no pre-seed of +0x60 (the mirror path is
  unmodified); no numpy_walk_shells re-entry added (all new code is in
  ap-gc/ap-obj/ap-run; the r92 face is untouched); no TypeRef
  synthesis; every store probe-before-STORE (only pre-existing face
  stores); never clobbered a wired word (try_lock reads only).
- The wedge fix touches the collector's SCAN SET traversal only —
  semantics preserved: an edge is pushed iff the child is
  registry-tracked/pending; contention now ABORTS the pass instead of
  blocking forever (the abort path already existed and is documented
  as the retry-at-next-threshold contract).


### DEFAULT-POSTURE UNCHANGED-NESS PROVEN (the wall-difference false alarm,
### resolved with a clean baseline build)

- A control confusion: the /tmp/r92_antipythony_v6 copy answered a
  DIFFERENT default wall (typing.py `defaultdict(partial(defaultdict,
  dict))` -> 'builtin_function_or_method' object is not iterable) than
  the r93 binary (`Cannot interpret 'numpy.float32' as a data type`,
  the documented stock wall). Bisected with a CLEAN BASELINE build:
  ba715908 with the R93 diff stashed, fresh target dir
  (/Volumes/tmp/aptarget/t5r93base), same probe -> the SAME
  'Cannot interpret numpy.float32' wall, rc=2, deterministic 3/3-style.
  CONCLUSION: the default posture is UNCHANGED by the R93 diff; the v6
  /tmp copy's provenance is stale/unreliable (its recorded sha matched
  but its behavior does not match the R92 report's live run — do not
  trust old /tmp copies; rebuild from the commit).
- The stash/pop was done with the diff FIRST exported to
  /tmp/r93_wedge_fix.patch (256 lines) and the four restored sources
  touched after pop (the stash-rule discipline); `git status` confirms
  the 4-file diff intact.


### BATTERY (the committed binary 12d8c0e4 / dd68564b678becac, serialized
### one-suite-at-a-time, scrubbed env, AP_PROBE_TIMEOUT_SECS=900)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11 passed; 0 failed |
| t5_npband_differential | 10 passed; 0 failed |
| t5_strdtype_differential | 11 passed; 0 failed |
| t5_addtype_differential | 10 passed; 0 failed |
| t5_r50_slotwrap_differential | 11 passed; 0 failed |
| t5_r53_scalarmethod_differential | 11 passed; 0 failed |
| t5_r55_cpudispatch_differential | 10 passed; 0 failed |
| t5_r56_unionsub_differential | 12 passed; 0 failed |
| t5_r58_issubtype_differential | 11 passed; 0 failed |
| t5_r59_rewire_differential | 11 passed; 0 failed |

EFFECTIVE TOTAL 108/0, zero signal exits. t5_npband counted once (the
same suite as npband). numpyexec took 207s (first-build cold cache for
its release test binary), the rest 5-10s each.

### DTYPES BAND (recorded live)

- venv numpy 2.4.3 on the ORACLE arm: DTYPES-REGISTERED 25/25 (the full
  25-name dtypes-module band on real CPython via
  /Users/caimlas/.venv/bin/python3.14; homebrew 2.4.6 also 25/25).
- Product, default posture: DTYPES-BEHIND-WALL True — the import stops
  at exactly the named wall (`Cannot interpret 'numpy.float32' as a
  data type`, the standing stock wall) and the band is behind it, the
  same record as R91/R92. The 17==17 family-band record is re-verified
  transitively by the strdtype suite (11/0, its dtypes-band pins green).

### VERDICT (the honesty rule applied)

- THE WEDGE: NAMED with sampled-stack proof + FIXED with A/B proof.
  DELIVERED.
- THE FIX: committed 12d8c0e4 on fix/t5-r93 (base ba715908, clean tree,
  fmt-clean --check). Commit carries NO unsafe additions (Mutex::try_lock
  is safe API; all collector reads read-only; no stores in the diff).
- THE PROBE: ADVANCED — the all-faces-ON + 0xe + mirror posture no
  longer wedges (2.1s vs 33 min); it now stops at the NEXT named wall
  (the second declined impl population; R94-priced above).
- NUMPY-OK: NO. All faces-ON probe count: 0 clean (the posture does not
  reach OK). GATES: ALL STAY DEFAULT-OFF — no gate flip without the
  >=10-consecutive-clean-proof, which does not exist.
- Default posture: UNCHANGED (bisect-proven with a clean no-diff
  baseline build; the stale-/tmp-binary false alarm documented above).
- Stock .so 700142ac re-verified at close (shasum live).
