# json-alloc: #364 allocator-campaign slice — allocator-class decision + transient-allocation removal

Branch: `perf/json-alloc` (cut from origin/main @ cefc78c2, 2026-12-13).
Row: `json.loads` 48K + 1MiB (p10 shapes, 71,558B / 1,080,957B payloads).
Bar: median-of-3 paired same-session legs vs CPython 3.14.7, byte-exact always
(gates below). DESIGN COMMITTED BEFORE CODE (this commit).

## 1. Where the leaf stands (post dict-floor verdict)

dict-floor section 6 closed S1/S2/S3 as landed and priced the remaining levers
as owner-gated: (1) the W3 NOT-NOW allocator-class decision — ap-obj PyString
allocation strategy; (2) parse_common fixed-cost trims. The owner has now
UNLOCKED the allocator-class decision at campaign scale. This leaf executes
that decision for the json.loads row: design first, then the highest-value
landable slice.

Current quiet-window medians (dict-floor sec 6, 2026-12-12): loads 48K
**0.685x** / 1MiB **0.872x** vs CPython 3.14.7.

## 2. Allocation inventory of the parse (per-token, precise)

Read from code @ cefc78c2 (`crates/ap-run/src/builtins_modules.rs`,
`crates/ap-obj/src/{value.rs,int.rs,dict.rs}`):

### Escaping allocations (CANNOT be arena-backed — the object outlives the parse)

| token class | site | allocs | notes |
|---|---|---|---|
| escape-free ASCII str value ≤22B | `string_value` → `new_ascii_slice` (value.rs:421) | **1** (Arc<PyString> header w/ Inline payload) | S3 landed |
| escape-free ASCII str value >22B | `new_ascii_slice` → `new_ascii` | 2 (Box<str> + header) | Box lane |
| non-ASCII / escape-decoded str value | `from_wtf8(Vec)` | 2 (Vec + header) | checked lane |
| object key, FIRST occurrence | memo miss → `string_value` + `key_memo.insert(key.into_owned(), ..)` | str mint + Vec<u8> memo key | distinct keys only |
| object key, repeat occurrence | memo hit (`key_memo.get(&[u8])`) | **0** | Arc bump only |
| dict container | `ParseLocalDict::new(hint)` → `seal` → `Gc::new(PyDict)` | 1 header + indices + entries vecs | vecs MOVE into the sealed dict |
| list container | `Vec::with_capacity(hint)` → `list(items)` | vec + header | vec moves into the list |

**Every returned Value holds memory allocated during the parse.** The parse
tree escapes `json_loads` by contract (the caller owns it), objects are
`Arc`-shared with global lifetime, and `Gc<T> = Arc<T>` demands a stable
address with a global deallocator. A parse-local arena that backs ANY of
these is a use-after-reset: the arena drops at `json_loads` exit while the
returned tree still points into it. **The W3 S3 projection's "arena sealed
at json_loads exit" shape is therefore UNSOUND for the returned strings —
the arena can only ever back TRANSIENT parse-internal allocations.** That
is the precise allocator-class statement this leaf commits to.

### Transient allocations (die before `json_loads` returns — arena/freelist ELIGIBLE)

| site | allocs | dies at |
|---|---|---|
| `num_span` (builtins_modules.rs:11322) — called for EVERY numeric token | **1 String per token** | dropped in `finish_int`/`parse_number` (only read to accumulate digits / parse f64; never stored into a Value) |
| escape slow path `out: Vec<u8>` | 1 per escaped string | moved INTO the PyString payload (`from_wtf8(v)`) — escape-by-design, not transient |
| `pairs` vec (hook mode only) | rare | hook-only |

The numeric-token `String` is the ONE remaining per-token allocation on the
hot path that is provably transient. p10 docs carry ~2 int tokens per record
(`id`, `score`) + ~4.4k records per 48K... ~17.6k records @1MiB → **~35k
needless malloc/free pairs per 1MiB parse**. CPython's scanner parses ints
straight off the char buffer with no intermediate copy (PyLong_FromString on
`(const char *)` with a bounded end pointer).

### The memoized-key table (status: LANDED — this leaf's design record)

CPython's `_json` scanner memoizes object keys per-parse
(`_json.c: _parse_object_unicode`, `s->memo`); repeat keys are O(1) pointer
reuse + INCREF. The ap equivalent is ALREADY IN (three landed stages):

1. ppfix-json/#67: `key_memo: HashMap<Vec<u8>, Value, FxBuildHasher>`
   (Fx non-crypto hasher — SipHash ~50ns/key dominated memo hits).
2. perf-p10-intern: the lookup BORROWS the decoded bytes
   (`HashMap<Vec<u8>, _>: Borrow<[u8]>`) — a repeat key pays ZERO
   allocations (the old shape `to_vec()`-ed every occurrence); the memo
   dies with the parser (parse-local, no cross-parse retention — CPython
   memo scope match).
3. perf-p10-raw: `ParseLocalDict::insert_raw` (dict.rs:667) — the memo
   serves the IDENTICAL PyString handle per key, so dup detection inside
   the parse-local dict collapses to an ADDRESS compare (no bytes walk),
   and the value moves in with no Arc bump. Soundness contract documented
   at dict.rs:650-666 (interning authority + parse-local DAG + no user
   code mid-parse).

Residual memo-hit cost per occurrence: Fx hash of the key bytes (~1ns/B),
one table probe, one Arc bump. This is already the CPython memo shape; no
further slice is priced above measurement noise. **The memo table is the
landed form of this leaf's named deliverable; what remains to execute is
the transient-allocation win + the allocator-class design record.**

## 3. Allocator-class decision (the owner-unlocked ruling, applied)

### Considered

**(a) Parse-local arena backing returned strings — REJECTED, UNSOUND.**
Values escape (section 2). Reset at `json_loads` exit dangles every Arc the
caller holds. No lifetime trick fixes it: `Gc<T> = Arc<T>` is a global
allocator contract; there is no `'doc` brand on `Value`.

**(b) Global PyString freelist (CPython's `_Py_freelist` shape) — PRICED,
NOT THIS LEAF.** Sound (freelist entries are globally recycled, not
parse-local), but it is an ap-obj crate-wide allocator-class change on the
shared mint chokepoints (`new_ascii`/`new_ascii_slice`/`from_wtf8`). S3's
own history is the caution: adding a branch to `new_ascii` perturbed the
str.join hot loop's codegen (+16-30% on the join probe) and was reverted
(3ac5f7e5). A freelist touches EVERY mint site (join, repr, names), needs a
thread-local or locked pool, and its benefit on json.loads is bounded by
the same ~0.4-0.6ms W3 priced for S3 — while risking the same codegen
instability. Owner-sequenced behind the repr-enum widening design table;
recorded as the follow-on lever, not executed here.

**(c) Remove provably-transient allocations in the json crate — EXECUTED
(this leaf).** No ap-obj change, no mint-path change, no codegen exposure:
the numeric lane stops materializing a `String` per token.

### Decision

Keep `Gc<Arc>` minting; execute (c); record (b) as the priced follow-on
with its soundness property (global recycling) and its risk (shared
chokepoint codegen) stated.

## 4. The executed slice: number lane drops the per-token String

`parse_number` (builtins_modules.rs:11719) scans the token span with
byte-identical CPython-exact strictness, then calls `num_span(doc, a, b)` =
`String::from_utf8_lossy(&bytes[a..b]).into_owned()` — **one heap String
per numeric token** — and hands it to `finish_int`, which for the p10
shapes (≤5 digits) immediately accumulates i64 digits and drops it.

Change: `finish_int` takes the digit slice `&'a [u8]` BORROWED from the
doc (all ASCII digits by the scanner's construction — `digit_run_end` +
explicit `.`/`e` gates), and the float/hook/Big paths borrow via
`str::from_utf8` (the span is `-?[0-9.eE+-]`-class ASCII → valid UTF-8 by
construction; the checked `from_utf8` is `expect`-guarded exactly like the
existing ASCII lanes). `num_span` remains ONLY on the `parse_float=` hook
path (opt-in, needs an owned String for the callback — rare). Zero
allocation per numeric token on the default path; the Big fallback passes
the borrowed `&str` to `Int::parse_base10` (which already accepts `&str`).

Byte-exactness argument:
- Values: identical decimal text → identical i64 accumulate / `parse::<i64>`
  / `parse::<f64>` / `parse_base10` results. `num_span`'s from_utf8_lossy
  was already a no-op validation on these spans.
- Error positions: every `json_error2` uses `start`/`p` scan positions,
  which do not move. The `Expecting value` arms in `finish_int` keep their
  exact positions.
- The `-`-alone / `0` / leading-zero / `1.` / `1e` strictness gates are
  upstream of the slice and untouched.

## 5. Memory-safety analysis (the required precision)

- `finish_int`'s `digits: &[u8]` borrows `self.bytes` (the doc slice,
  `&'a [u8]` outliving the parser); the borrow ends at `finish_int`'s
  return — no stored reference, no escape (Smi is an unboxed i64; Big owns
  its chunks; f64 is a plain float).
- `str::from_utf8(...).expect(...)` on digit spans: the scanner only admits
  ASCII digits/sign/exponent bytes into these spans (byte-exact stop
  semantics pinned by fix_json 146 + G.err.20-24 pins), so the expect is
  a mint-invariant debug guard, same contract as `new_ascii_slice`'s
  `debug_assert!(s.is_ascii())`.
- No allocator-class change: every object the caller receives still mints
  through the landed single-alloc/Box lanes. Nothing in ap-obj is touched.

## 6. Gates (Class-S adjacent — byte-exact always)

- fix_json differential **146/146** (default route; error-parity group G
  covers the touched strictness gates).
- `gh364_json_s1_s2_pins` **11/11** (S1/S2 lanes around the change).
- ap-obj lib **56+**/green + cpython_differential 25/25 + dict suites
  (untouched code, regression proof).
- values corpus **53/53**, stdlib corpus (byte-exact suite; the landed
  base binary's 6 known-red stdlib rows verified base-identical before
  and after), gc corpus (base-identical).
- loads bench: 48K + 1MiB p10 payloads, median-of-3 paired same-session
  legs, CPython 3.14.7 same-session pairing; load < 4 rule enforced
  (re-pair if violated).

## 7. Measured verdict (landed, two confirmation rounds, same-session CP pairing)

Commit 3cbb54dc (borrowed digit span). Paired median-of-3 legs, APX binary
vs CPython 3.14.7 in the same session, p10 payloads (71,558B / 1,080,957B),
host load ~8-9 (sustained-busy box; both rounds' CP legs stable within ±3%):

| row | before (base cefc78c2) | after (3cbb54dc) | lane lift |
|---|---|---|---|
| json.loads 48K (71,558B) | 0.621-0.663x | **0.681-0.693x** | 1.045-1.096x |
| json.loads 1MiB (1,080,957B) | 0.819-0.867x | **0.890-0.903x** | 1.041-1.087x |

Per-parse absolute deltas: 48K 522-549 → 500-514µs; 1MiB 7,081-7,236 →
6,516-6,896µs. Tiny-doc probe (105B doc): 2,535 → 2,502ns/parse (lane
1.013x — the doc has 2 numeric tokens; fixed costs dominate that row as
priced).

Gates at the measured commit: fix_json **146/146** (0 mismatches),
gh364_json_s1_s2_pins **11/11**, ap-obj lib 58/58 + cpython_differential
25/25 + dict suites 13/11/5, ap-run gc_differential 10/10, values corpus
53/53 (0 fails), stdlib corpus byte-identical to the landed base binary
(6 known-red rows base-identical before and after, incl. gc018 output
bytes diffed equal). Int/float edge sweep (i64 boundaries, 19/20-digit,
50-digit Big, exponents, -0.0, parse_float hook) byte-identical to base
AND to CPython 3.14.7.

**The rows do NOT reach 1.10x.** The lift is real (two rounds agree, the
CP pairing is stable) but bounded: the residual is the escaping mint
chain (section 3(b), global PyString freelist/repr-widening — owner
sequenced) and the per-parse fixed costs. This leaf's honest deliverable:
the allocator-class design ruling (arena UNSOUND for returned values),
the landed memoized-key table design record, and the transient-allocation
slice executed with a measured 4.5-9.6% lane lift, byte-exact.
