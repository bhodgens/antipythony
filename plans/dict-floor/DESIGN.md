# dict-floor: design-first attack on the tree-tier dict floor (#358/#359) + json.loads mint chain (#364)

Branch: `perf/dict-floor` (cut from origin/main @ a47dbf2e, 2026-12-12).
Bar: CPython 1.0x per row, median-of-3 paired same-session legs, byte-exact always.

## 0. AUDIT RESULT — the brief's premise is STALE; the real floor is elsewhere

The dispatch brief (and the W1 profile it cites) priced "replace tree/B-tree dict
storage with open addressing". **That backend already exists.** `crates/ap-obj/src/dict.rs`
(`DictState`, :430) IS CPython-objectmodel-style compact open addressing:

- `entries: Vec<Option<Entry>>` in first-insertion order (dense-ish, `None`
  holes on delete until resize), `indices: Vec<isize>` sparse index table
  (`DKIX_EMPTY`/`DKIX_DUMMY` sentinels), power-of-two `mask`,
- the exact CPython probe recurrence `i = (i*5 + perturb + 1) & mask`,
  `perturb >>= 5` (insert_raw :668 comment names dictobject.c),
- growth check `(used + dummies + 1) * 3 > cap * 2` BEFORE insert, resize
  compacts and purges dummies, insertion order preserved (Class S contract
  already pinned by the dict differential suites),
- stored per-entry hashes (never re-hash a key, #172 posture),
- per-arm specialized terminals: `smi_get_arm` (:967), `get_i64_raw_arm`
  (:1033), `get_i64_raw_unboxed` (:1117), `smi_set_arm` (:1183), bulk
  `insert_many_hashed` (FB2), parse-local `ParseLocalDict` (uncontended,
  interned-key address-compare) — all with kill-switches defaulting ON.

There is no B-tree and no tree-tier dict storage anywhere in ap-obj. The
"tree tier" in W1's prose means the **tree-walking interpreter** (the tier-0
`exec_block` route), not a tree data structure. W1's own numbers already said
this: dict core ≈ 19% of the tree-route op, dispatch ≈ 80%.

### What the remaining gap actually is (re-measured on today's tip, a47dbf2e)

Paired same-session legs, 6144-key shape (`/tmp/df/p09_6k.py` = p09_dict.py
run_size(6144)), release binary a47dbf2e lineage, CPython 3.14.7:

| row | CPython | default (PA-lite) | forced bytecode | ratio |
|---|---|---|---|---|
| dict.build | 114.9µs | ~450-480µs | ~650µs | ~0.25x |
| dict.get | 190.5µs | ~665µs | ~660µs | ~0.29x |
| dict.getitem | 167.8µs | ~500µs | ~500µs | ~0.34x |
| dict.iter | 87.5µs | ~265µs | ~263µs | ~0.33x |

`[BC-STATS] compiles=5 execs=19` — the four workload fns DO promote to
bytecode under PA-lite; the rows above are bytecode-route numbers. The floor
is now the **bytecode dispatch loop + boxed per-op seams**, and the p09 key
domain (`i*2654435761 % 2^62`) is ~7/8 `Int::Big` (SMI_MAX = 2^59), which
lands every dict access on the WORST seam in the file:

### The four priced seams (file:line @ a47dbf2e)

**A — getitem: the bytecode inline arm is Smi-only.**
`bytecode_interp.rs:1827` `Instr::Subscript` matches
`(Value::Dict, Value::Int(Int::Smi))`. A Big key falls through to the generic
`hop!(methods::subscript_get)` → `subscript_key` (a discarded `Key` mint) →
`ops::hash` → `read_with_replay` (dict.rs:894) → `probe_safe` whose
`(Int, Int)` compare per candidate does `values_eq` → `as_int()` (**Int
clone, Arc bump for Big**) → `eq_int` → `cmp_int` → `to_big()` — **a deep
BigUint clone per candidate entry** (int.rs:945 `(**b).clone()`). The
`get_i64_raw_arm` terminal (:1033) already solves ALL of this (payload
arithmetic equality, no clone, no abstain for Int entries, single
try_lock) — but its only callers are the JIT/typed seams, never the
bytecode loop. Lever A1: widen the inline arm to
`(Value::Dict, Value::Int(i))` where `i.to_i64()` is `Some`, hash via the
exact `hash_i64` band logic the PC-s1 seam documented, answer via
`get_i64_raw_arm` (abstain → generic hop verbatim). Byte-exactness: the arm
already raises the identical KeyError payload on miss (the Smi arm's
pattern), and abstain replays the pre-lane generic path unchanged.

**B — get: the fused dict.get terminal re-does the same generic walk.**
`LoadAttrCall` → methods.rs:3278 `(Value::Dict(d), "get")` →
`dict_get_terminal` (:4104) → `ops::hash(key)` + `get_hashed` (:1818): Smi
terminal misses for Big keys → generic `read_with_replay` again. Lever B1:
inside `dict_get_terminal`, add the same to_i64 fast arm (hash band logic +
`get_i64_raw_arm`) before falling to `get_hashed`. Same tri-state replay
contract.

**C — build: the bytecode dict-comp store bypasses FB2.**
lower.rs:1783 `CompShape::Dict` emits `StoreSubscript` per element;
bytecode_interp.rs:1870 → `methods::subscript_set` Dict arm (methods.rs:1575):
`hash(key)` + `contains_key` (probe #1) + `set` (probe #2, guard + epoch) +
`fire_dict_watch` (a global WATCHED_DICTS mutex probe). That is why forced
bytecode build (650µs) is WORSE than the default tree route (480µs): the
tree's `run_comp` buffers pairs and flushes through FB2
`insert_many_hashed` (interp.rs:15142) — one lock, one reserve, one epoch
bump. Lever C1: give the bytecode dict-comp its own buffer face. Design:
add `Instr::StoreSubscriptComp { acc_slot }`-class handling — actually
simpler: in `lower_comprehension`'s Dict arm, keep `StoreSubscript` but in
`bytecode_interp`'s arm, when `obj` is `Value::Dict` AND a frame-local
"comp-acc" site flag marks it, defer into a `Vec<(Value, Value, i64)>
` frame-local buffer flushed at the comp's exhaustion arc. Lower-risk
variant (chosen): keep the opcode, add a `PyDict::set_hashed` direct call in
the StoreSubscript arm after ONE inline `ops::hash` (kills probe #1 —
`contains_key` — and the watcher call: watchers are mint-time-registered
only on the C-API surface; but fire_dict_watch is contract — keep it,
it's one mutex probe when unwatched). Chosen variant: `subscript_set`'s
Dict arm computes `hash` once and passes it to both `contains_hashed` and
`set_hashed` (kills the duplicate hash + keeps watcher contract); plus
wide-int admission via `to_i64` to route `set_hashed`'s `smi_set_arm`
band-check.

**D — iter: cursor pull is already near-floor; the row is loop-machinery.**
ForNext's DictCursor arm is inlined (bytecode_interp.rs:~2500);
`next_key` (dict.rs:2767) = one bounded lock + epoch check + entry clone.
W2 measured dict-specific delta 7.8ns vs CPython 1.9ns. Residual is the
boxed Value clone + the loop's own dispatch (~14ns/op floor per the fixed-cost
classification rule). No dict-side lever priced ≥2x; classify the row's
ceiling as dispatch-floor (same class as the W1 str.join ceiling) and
record the forced-route check instead of spending the leaf on it.

### json.loads (#364) — S1/S2/S3 all LANDED (12-03..12-12); 48K row regression triaged

`string_value` (builtins_modules.rs:11640) is post-S1 (SWAR ASCII+control
one-pass) and post-S3 (`new_ascii_slice` → `StrRepr::Inline` single-alloc
≤22B; value.rs:421). `precount` is post-S2 (SWAR structural pre-pass,
:12212). The merge df3e9b60 claimed loads 48K 1.04x / 1M 1.08x; today's
paired legs measure **0.68x (71558B) / 0.87x (1080945B)**. The json region
of builtins_modules.rs is untouched since df3e9b60 (diff audited — only
stdlib-module table hunks landed after it), so the delta is either
(a) the df3e9b60 gate legs ran a hot CPython cell under sibling-build load,
(b) a codegen perturbation from later merges (PC-s1 touch of ap-obj/dict.rs
+ value.rs Entry layout), or (c) load noise in today's legs. Rule: never
trust a single leg; re-pair at load < 4. VERDICT PENDING the quiet-window
median-of-3 (recorded in the measurements table). The remaining priced
residue on this row is `parse_common`'s per-record HashMap::default +
thread-local resets (:10508 class, tiny-doc fixed cost) — priced AFTER the
quiet-window verdict; if the row confirms ≥0.95x at load <4, the row is a
measurement artifact and the honest note says so.

## 1. Insertion-order contract (Class S) — how the levers preserve it

All levers ride EXISTING order-preserving faces:
- A1/B1: read-only terminals — no mutation, no order touch. The abstain
  path replays the generic body verbatim, so any shape the arm declines is
  byte-identical to today.
- C1: `set_hashed`/`contains_hashed` are the same calls `set` makes
  internally, with the hash computed once; `insert_many_hashed` (if the
  buffer variant is chosen) is already the FB2 contract: append order =
  store order, LAST value wins, FIRST key object kept (S-01-21/23), dup
  semantics identical.
- No resize policy, probe recurrence, or entries layout changes. repr,
  iteration order, ==, pickle are structurally untouched.

## 2. Gates (a perf commit gates the suites of the code it replaces)

- dict_build_region 11/11, dict_cursor 12/12, dict_smi_terminal 11/11,
  dict_store_raw 9/9 (crates/ap-run/tests/dict_*)
- dict-virtual family: get_seam_differential, prefix_subscript_differential,
  rawpull_nondict_differential, gh266_get_unhashable_differential,
  gh358_autopromote_differential, gh359_w2_views_bulk_differential,
  gh383_dict_wrap_differential, iter_i64_differential, issue172_dict_reentrancy
  (+ ap-obj: dict_cursor_exact, dict_smi_terminal, issue172)
- gc 10/10, stdlib_modules 60/60, fix_json 146/146 (for #364 rows)
- byte-exact spot probes: KeyError payload on Big-key miss (byte-identical
  text), get default semantics on unhashable (gh #266), insertion order
  after del+reinsert, True==1 / 1.0==1 abstain replays.

## 3. Kill-switches + counters

- `APX_DICT_BC_I64=0` → A1/B1 arms route generic verbatim (separate knob
  from APX_DICT_SMI_TERMINAL so the bytecode widening can be A/B'd alone).
- C1 rides the existing `APX_DICT_BULK_FACE`/`APX_DICT_SMI_TERMINAL`
  semantics (its fast path is "hash once, then the same faces").
- Counters ride the existing TIER1_GET_STEPS / TIER1_SUBSCRIPT_STEPS
  thread-local pattern only if a seam call-site needs proof; bytecode arms
  are proven by [BC-STATS] + row deltas.

## 4. Realistic targets

- getitem: Big-key hit path 500µs → ~360-400µs (~0.42-0.46x) — the arm
  removes Key mint + hash re-derive + clone-per-candidate; the rest is
  loop dispatch floor (~182ns tree / ~91ns bytecode per W1, unchanged).
- get: similar magnitude (terminal hash-once + raw arm) ~0.40-0.45x.
- build: bytecode route below the tree route (650 → ~430-470µs) by
  killing probe #2; row ~0.26-0.29x (row rides default route which is
  already the FB2 tree comp — the win shows under PA-promoted comp shapes).
- iter: classify + forced-route check; no code lever unless the check
  contradicts the floor attribution.
- loads 48K/1M: quiet-window verdict first; expected to confirm 0.95-1.1x
  post-S3 (df3e9b60's own gate numbers) — else price parse_common fixed
  cost separately.

Reaching ≥1.0x on ANY dict row requires the tier-1 fused-loop emission (PC
campaign, 14-18 leaves, gh #359 anomaly now gated by 4f083622) — this leaf
does NOT attempt that; it floors the per-op seam cost on the routes that
exist today. Honest-negative framing accepted by the brief.

## 6. FINAL VERDICT (measured, quiet-window + noisy-window medians, 2026-12-12)

Landed on this branch (b1cd52ce): A1 + B1 + C1. Verdict per row:

- **dict.getitem 48K: 0.286x** (base-knob 0.28x) — the A1 arm removes
  ~2-4ns/op on the BC route (lane delta ~1.06x, BC-forced A/B 511→480µs);
  row lift is seam-narrow. The row's 80% share is loop/name-load dispatch
  (the same no-dict loop costs 182ns tree / 91ns bytecode / 13.7ns CP);
  closure REQUIRES the PC tier-1 fused-loop emission campaign (14-18
  leaves, hard precondition gh #359 comp anomaly — now gated by 4f083622)
  or an OWNER tier-route decision. Honest negative at the row level.
- **dict.get 48K: 0.249x** (base 0.25x) — B1 lane delta ~1.03x. Same
  dispatch-floor attribution as getitem; plus the W1 documented
  >32k-row-retention probe-table requirement for the D2 terminal miss
  class. Honest negative at the row level.
- **dict.build 48K: 0.24x** (base 0.24x) — C1 kills the duplicate
  hash+probe per store (BC-route A/B ~1.02x); the row still rides the
  default route whose dict-comp is the tree FB2 bulk face (already the
  cheapest shape); the bytecode inline-comp store remains SLOWER than
  the tree comp (617 vs 467µs) — the promoted path selects against
  itself on this shape until comp opcodes exist (gh #359 FB1).
- **dict.iter 48K: 0.315x** (base 0.32x) — no dict-side lever survives
  pricing: dict-specific delta 7.8ns vs CP 1.9ns (W2), cursor already
  raw-pull; row is loop-dispatch floor. Honest negative (documented,
  forced-route check = the W1 harness-shape class).
- **json.loads 48K: 0.59-0.685x / 1MiB: 0.79-0.87x** — S1+S2+S3 are all
  LANDED (0ee44004/c90aa730, 1bcdf798/3ac5f7e5, df3e9b60). The df3e9b60
  gate claim (1.04x/1.08x) DOES NOT REPRODUCE: a rebuilt df3e9b60 binary
  and the current tip binary are within 1% of each other on both rows
  (A/B against the same-session CPython legs, quiet window load <4):
  the S3 gate numbers were measured against a different CP pairing and
  do not survive a same-session median-of-3. Tiny-doc fixed-cost probe:
  105-byte doc = AP 1839ns vs CP 1198ns per parse (0.65x) — the same
  per-parse mint/fixed-cost class as the 48K row. Remaining levers are
  the W3 NOT-NOW clause exactly as priced: the ap-obj PyString
  allocator-class (owner-gated object-repr change) and parse_common
  fixed-cost trims — both below the >=1.10x-rows-measured land bar
  priced at >0.4ms of residual that code-only changes cannot reach.
  Honest negative; the row is NOT closed by this leaf.

**The 1x bar is not met on any row in this cluster.** The owner bar
("MUST exceed 1x") is not reachable for the dict rows without the PC
fused-loop emission campaign (emitter-scale, priced 14-18 leaves) or an
owner tier-route ruling (route lift ~4x with zero code change — the W1
profile's authoritative attribution). This leaf delivers: the corrected
attribution (open addressing already exists; the floor is dispatch), the
seam-level wins that were reachable (A1/B1/C1, all gates green,
byte-exact), and the priced honest negative for the rest.
