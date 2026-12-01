# NEXT-NURSERY-DESIGN — registry-insert nursery round 2 + lazy BoundMethod mint

Session: 2026-11-30, leaf P09/P10 lever (hot-path-parity follow-up to the
01-nursery wave). Branch `tier1-nursery2`, worktree
`/Users/caimlas/git/.wt/hpnursery2`, forked from main @ `75e33802`.
Gate env: `APX_NURSERY=1`; default-off = byte-exact by construction.

## 1. Survey (read-only, main @ 75e33802)

### What the first nursery wave already landed (branches merged to main)

- **hp-nursery** (`78d29ed`, `a5e2b65`, `2373b6a`, all in main): the
  thread-local registration **ledger**. Every mint = one `Vec::push`
  (~3ns); flush at 2048 rows runs the registry critical section +
  allocation-count ladder; dying-young shortcut skips registration for
  dead-at-flush plain containers. Report: 01-nursery/report.md.
- **hp-lazydunders** (`043e639..e35394c`, in main): unregistered attrs
  payload (`PyDict::new_unregistered` in `PyObject::new`) + the
  `fast_eligible` arm at the top of `attr_get` for Dict/List/Set
  receivers + `fast_bound_mint` in bytecode_interp.rs.

### Why the P09/P10 rows are still red ON THIS LINEAGE

Wave-P capture (tree `b1abbb72`, binary sha `7d74…`, committed) is post-merge.
Both prior levers are IN the measured binary. Live isolation probes
(wave-P binary, APX_TIER=bytecode, quiet-ish, N=32768, ns/elem best-of-5):

| probe | ns/elem | reading |
|---|---|---|
| `for k: D.get(k)` (full row shape) | 124.5 | the row the gate measures |
| `D.get` bare attr read, result discarded | **1468** | the mint is NOT elided when the bound method outlives the statement |
| `g = D.get` once, `g(k)` per iter | 160.2 | mint-once + call ≈ fused dispatch + 35ns |
| bare `for k` loop floor | 54 | walk floor (03-jit-for-loops territory) |
| `D[k]` getitem | 109.7 | no mint at all — 15ns under the get row |
| dict.build (dictcomp) | 94.9 | dict insert + walk |

CPython (same host, same probes): get ≈ 45-52ns/elem, getitem ≈ 40,
build ≈ 18-20. Hence 0.22-0.33x rows: the ~124ns get row is mint-fused
route + walk; the mint share of `D.get`-attribute-expression shapes
(not the fused `D.get(k)` call shape, which skips minting entirely via
the fp-calls direct dispatch) is ~25-50ns of every get row, and the
`attr_only` reading shows the worst case is ~1.4µs PER MINT when reads
escape the fused call guard.

### Where the mint cost actually is (post-first-wave)

`PyObject::with_self` (object.rs:166) = `PyObject::new` + one mutex
store. `PyObject::new` allocates **~19 interior locks** (Mutex/RwLock
inits), a `name: String` heap alloc per mint (`name.into()` from a
`&'static str`), TWO unregistered PyDict payloads (attrs + dunders,
each = Arc alloc + 8-slot indices Vec), registers via the ledger (3ns)
— then the Arc strong-count cascade when it dies.

Remaining per-mint decomposition (fix-c + lazy-dunders-baseline +
this survey):

| component | est. ns |
|---|---|
| Arc<PyObject> alloc (5-pointer-ish struct, ~19 locks) | ~150-250 |
| attrs PyDict payload (Gc alloc + indices Vec) | ~80-120 |
| dunders PyDict payload (same) | ~80-120 |
| `name` String alloc | ~30-60 |
| receiver Value clone (Arc incr) | ~10-20 |
| ledger push | ~3 |
| drop cascade (19 lock drops + 2 dict drops + Arc decs) | ~100-200 |
| **total raw mint** | **~450-780 (observed ~840-1470 depending on load)** |

The gc REGISTRY side is already batched (~3ns/mint amortized) — the
**registry-insert nursery (round 1) has nothing left to give the
dict.get/getitem rows**. What remains is the OBJECT-side mint floor,
and the ~25ns/object/pass young-gen scan that stays even for
dying-young objects that survived to flush (wave shape: `d.get` mints
one BoundMethod per read; at 32k reads/leg the flush sees ~2048-row
batches where most BoundMethods are already dead → shortcut fires —
but the objects still pay alloc+drop INSIDE the timed region).

### The 8 red rows and what each actually needs

- **dict.getitem x3 / dict.build x3** (0.18-0.33x): getitem has NO mint
  (probes prove it) — the gap is dict core (probe/resize/Value clones)
  + walk floor; build is dict insert + walk. Nursery lever CANNOT flip
  these; the honest residual is dict-core + tier-0 dispatch (owned by
  02-dispatch/03-jit plans). Any nursery delta here is bounded by the
  json.loads-style output-mint tail.
- **dict.get x3**: same walk floor + call dispatch; mint NOT on the
  fused path. Mint lever helps `hp_mint.py`-shape code, not the row.
- **json.loads x2** (0.487/0.294): parser kernel + per-Value boxing +
  the output-mint tail (one dict per JSON object). This is the one row
  family where mint cost is genuinely on the path — 48KiB structure ≈
  300 dicts + 1.3k lists per loads; at ~700ns/dict-mint that's ~0.2ms
  of a ~2.1ms row (~10%). Real but not row-flipping alone.

**Quantified honest position**: the ~985ns registry-insert premise was
post-batching measured at ~3ns amortized mint-side; the remaining floor
is object-mint ~700ns and young-pass ~25ns/object. Neither >=1.15x row
improvement is reachable from a registry-side nursery on these rows;
the round-2 lever must attack the mint itself (P10 tail + dict.get
non-fused shapes) and the P09 rows' shared alloc floor (the per-Entry
Value clones inside dict.set are NOT mint-site costs — out of scope
here, owned by dict-core).

## 2. Round-2 design

### 2a. Registry-insert nursery round 2 — "proxy-header mint" (gate: APX_NURSERY=1)

NOT a bump arena: `Gc<T> = Arc<T>` and Arc payloads cannot move — the
original arena design was already correctly abandoned by round 1's
report. What CAN be amortized is the PyObject **header materialization**
for the highest-volume mint kind (BoundMethod):

- **Lazy fields**: split `PyObject::new` into a `new_proxy` variant
  (BoundMethod-only, behind the gate) that materializes:
  - `name: String` → `name_static: &'static str` union (a BoundMethod's
    name is always an intern-able static from the method tables);
  - `attrs`/`dunders` dicts → `OnceLock<PyDict>`-style lazily
    materialized payloads (empty for 99.9% of BoundMethods);
  - untouched fields keep their Mutex (the field set is public API
    across crates; a full struct split is out of a 1-leaf budget).
- Fence invariant: an unmaterialized payload is EMPTY — `edges_of`
  walks `attrs`/`dunders` under the parent lock; an empty payload has
  zero edges. Materialization is idempotent under the existing parent
  Mutex discipline. Unboxed-list fence untouched (no list code changes).
- MMTk/barrier semantics: registration ledger path unchanged; the
  proxy object registers exactly as before (~3ns). No barrier
  interactions: the runtime has no write barriers today (Arc counting
  GC); nothing new introduced.
- RED-first pin: ap-gc/ap-run test asserting a proxy BoundMethod
  reads `f.__name__`/`f.__self__`/`repr(f)` and (after force
  materialization via attr store) equals a non-proxy mint byte-for-byte.

### 2b. Lazy BoundMethod mint — observability-bounded non-mint

CPython pins (probed + committed in lazy-dunders-baseline.md):
`d.get is d.get` → False per read; `d.get == d.get` → True (value-eq);
`type(d).get is type(d).get` → True; `d.get.__self__ is d` → True;
`gc.get_referrers`/weakrefs on the minted object are observable only
if the minted object ESCAPES the read expression.

The remaining red shapes mint because a call site falls through the
fused guard (kwargs, 3-arg, non-Name receivers, `map(D.get, ...)`,
`sorted(..., key=D.get)`). Design (gate-scoped):

- **`D.get` used as a first-class value** (passed/stored): MUST keep
  minting a fresh object per read (identity pin) — no change.
- **Non-mint bound-tuple dispatch**: extend the bytecode LoadAttrCall
  direct-dispatch table (currently append/get/add + the via_call_method
  list) with the remaining family-gated primitives (dict keys/values/
  items/pop/setdefault, list insert/extend/remove, set family). This
  is mint ELISION at the call site — already the proven pattern — not
  a semantics change. Gate: only shapes where `call_method`/
  `call_builtin_values` answer byte-identically (same dispatcher the
  mint route would reach; the IC plan machinery already memoizes the
  decision).
- BoundMethod mint never memoized anywhere (identity pin preserved);
  the 2a proxy mint makes the escapes that DO mint cheap.

### 2c. Flushing/nursery flush path (RED-first pins)

The flush path is round-1 code, already merged. Round-2 pins added:
proxy mint flushes through the same ledger row; a flush boundary
between mint and `is_tracked` read sees identical state (existing
gc007-style test, extended to proxy objects).

## 3. Expected deltas (honest)

| row family | mechanism | expected |
|---|---|---|
| dict.get x3 | 2b elision on non-fused shapes; the BENCH row is already fused → **near-zero row delta** | <1.05x |
| dict.getitem/build x3 | no mint on path → **no row delta from this leaf** | ~1.0x |
| json.loads x2 | 2a proxy mint trims the per-dict-mint output tail (~10% of row) + 2b elides any method-shaped reads in the json path | 1.02-1.10x — below the 1.15 LAND bar alone |

**Landing verdict (pre-registered):** unless the combined lever clears
>=1.15x on a measured row, the gate stays default-OFF, the design doc
is the deliverable, and the residual is re-filed: P09 rows → dict-core
+ dispatch floor (02-dispatch / 03-jit-for-loops), P10 rows → parser
kernel + Value boxing. This pre-registration follows the wave-P gate
table's own honest-gap routing.

## 3b. MEASURED VERDICT (2026-11-30, both rounds run) — LEVER MISS

Branch `tier1-nursery2` (this worktree), commits `c46d10a8` (ap-obj
proxy mint + APX_NURSERY flag) + `43585681` (ap-run wiring at both
mint sites + 5 RED-first pins, proxy_mint_pins 5/5). Binary sha
`1c96508e0e593ff9d9bd93796e8846b7665a2d6a4f6f281394fc44f5154bf4af`.

Round 1 (gate legs ran at load 4.4-5.4 — gate-on always second, riding
load decay): get-row medians read 1.14-1.20x but the all-3-legs>=1.0
rule FAILED on every candidate. Round 2 (quiet window, load
2.98-3.83): the deltas collapsed to noise-band. Per-row verdicts,
3-run median on/off, quiet-window round 2:

| row | off | on | on/off | verdict |
|---|---|---|---|---|
| dict.get_32k | 0.234 | 0.245 | 1.048 | FAIL (legs 0.991/1.048/1.094) |
| dict.get_32k→262144 | 0.229 | 0.244 | 1.066 | FAIL (leg1 0.833) |
| dict.get 49152 | 0.222 | 0.231 | 1.037 | FAIL |
| dict.getitem_32k | 0.288 | 0.315 | 1.096 | FAIL (leg1 0.916) |
| dict.getitem 49152 | 0.216 | 0.217 | 1.008 | FAIL |
| dict.build all 3 | ~1.00 | ~1.00 | 0.99-1.03 | FAIL (no mint on path) |
| dict.iter all 3 | ~1.00 | ~1.00 | 0.97-1.02 | FAIL |
| json.loads 48KiB | 0.448 | 0.426 | 0.951 | FAIL |
| json.loads 1MiB | 0.272 | 0.264 | 0.985 | FAIL |

**0/8 rows land. Honest-stop reached (2 rounds). The gate stays
default-OFF on the unmerged branch.** Raw legs committed at
`tests/bench/primitive/nursery2-captures/` (round 1 + round 2).
Evidence issue: gh #81.

The proxy mint itself DOES work where mints are paid: raw mint probe
(attr_discard) 1098->1019ns (-7%); surfaces byte-identical (pins).
The bench rows never pay the mint (fused `D.get(k)` call sites mint
nothing — fp-calls direct dispatch; getitem/build are walk+dict-core;
json.loads mints PyDicts, not PyObjects). Residual routing is
unchanged from §3: P09 → dict-core + dispatch floor; P10 → parser
kernel + PyDict mint tail (a *PyDict*-shaped nursery is a different
lever from the PyObject one measured here).

## 4. Gate plan

- cargo test --workspace (gate off) — sibling-lane discipline.
- cargo test -p ap-run -p ap-gc -p ap-obj --release (gate on).
- 7 diff gates + conform values/stdlib on the gate-on tree.
- P09/P10 slices, 3-run median, bytecode tier, quiet window,
  same binary-sha discipline as the committed capture.
