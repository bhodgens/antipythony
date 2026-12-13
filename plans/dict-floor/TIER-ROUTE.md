# TIER-ROUTE: all tree-tier dict ops route to the bytecode terminals (#358/#359)

Branch: `perf/tier-route` (cut from origin/main @ cefc78c2, 2026-12-13).
Authority: OWNER RULING on gh #358 (comment 6, 2026-12-12) — the closure
requirement "PC tier-1 fused-loop emission campaign OR an owner tier-route
decision" is resolved in favor of the TIER-ROUTE, scope "route all dict ops
through the bytecode terminal". Owner bar: every measured row MUST exceed
1.0x CPython. Design-first: this doc is COMMITTED before any code.

## 0. Ground truth on this tip (measured, 2026-12-13)

The dict-floor leaf's verdict stands: the ap-obj dict core already is
CPython-style compact open addressing, and the bytecode terminal family
(smi/big get/set arms, hash-once store, bulk face, raw-pull cursors) is
landed, proven byte-exact, and kill-switched. What changed since that
verdict: PA-lite (gh #358 autopromote) is now DEFAULT-ON, so the p09 bench
rows already promote to the bytecode tier on the default route:

- `[AUTO-PROMO] promos=5 lower_fallbacks=0` + `[BC-STATS] compiles=5
  execs=19 fallbacks=0` on the p09 32k shape (verified this session).
- Baseline medians-of-3 (this branch's release binary @ cefc78c2, APX_TIER
  unset = PA-lite default, paired same-session CPython 3.14.7 legs, load
  12-16 — tagged load-contaminated, pattern-stable across all legs):

| row | CPython | AP default | ratio | AP forced-bc | ratio |
|---|---|---|---|---|---|
| dict.build 48KiB | ~603µs | ~2676µs | ~0.225x | ~3056µs | ~0.20x |
| dict.get 48KiB | ~1050µs | ~4050µs | ~0.26x | ~4110µs | ~0.26x |
| dict.getitem 48KiB | ~1090µs | ~3197µs | ~0.34x | ~3269µs | ~0.33x |
| dict.iter 48KiB | ~458µs | ~1907µs | ~0.24x | ~1931µs | ~0.24x |

(Note: the dict-floor doc's own quiet-window rows ran 0.24-0.315x; the
absolute µs here run higher under load-16 but the per-row shape matches.)

So the rows are ALREADY on the bytecode route. The tier-route leaf's real
work is therefore NOT "flip the default tier env" — it is to (a) find the
remaining op cost on the bytecode route itself and route each op through
its CHEAPEST landed terminal, (b) route the few tree-tier-only call sites
that never reach a terminal, and (c) measure honestly against the 1x bar.

## 1. Per-op route map (tree call site -> terminal entry)

Op inventory — every dict op reachable from the tree-tier interpreter,
with its current default-route entry and its target terminal:

| op | tree call sites | bytecode call sites | current default-route entry | target terminal | new code? |
|---|---|---|---|---|---|
| getitem `d[k]` | interp.rs:5063 Expr::Subscript -> methods::subscript_get | Instr::Subscript arm (smi + i64 inline arms, then subscript_get) | bytecode arm (promoted) + generic probe for undecidable key classes | get_i64_raw_arm / smi terminal (LANDED, cefc78c2 A1) | widen bytecode arm key classes; tree arm gets the same i64 arm |
| getitem STR keys | same | same | generic probe_safe (values_eq str compare) | get_str_decidable intern-address arm | NEW: str-key inline arm in bytecode Subscript + tree arm |
| store `d[k]=v` | interp.rs:3718 Stmt::Assign target -> methods::subscript_set (hash-once + contains_hashed + set_hashed + watcher, C1 landed) | Instr::StoreSubscript -> subscript_set | same face | set_hashed (smi_set_arm inside, LANDED) | none — verify; NEW smi-inline store arm for bytecode |
| del `del d[k]` | interp.rs:2361 -> methods::subscript_del -> PyDict::pop | (bytecode falls to same) | PyDict::pop (hash_of + probe_safe) | pop terminal (no raw arm exists) | route parity already holds; no lever priced |
| contains `k in d` | interp.rs:6145 contains() Dict arm (hash once + contains_hashed_decidable) | Instr::Compare In -> compare_values_pub -> contains() | same face | contains_hashed_decidable (LANDED) | none — verify; keep as the `in` route on both tiers |
| build dictcomp `{k:v ...}` | interp.rs:15142 run_comp buffers -> insert_many_hashed FB2 | BuildDict + StoreSubscript per element -> subscript_set | default tree comp = FB2 bulk face; BC comp = per-store seam (SLOWER, 617 vs 467µs, dict-floor verdict) | insert_many_hashed FB2 (LANDED) | none — the promoted route self-selects; verify no regression |
| build display `{...}` | Expr::Dict -> PyDict::new + per-pair d.set | Instr::BuildDict -> per-pair dict.set | per-pair set | insert_many_hashed FB2 | NEW: BuildDict buffers pairs and flushes through insert_many_hashed (one lock, one reserve, one epoch bump) — semantics preserved (push order, FIRST-key-kept, dup overwrite; unhashable-key TypeError minted at buffer time exactly as d.set raises it today) |
| get `d.get(k[,d])` | tree fused issue-#39 arm + call_method -> dict_get_terminal | LoadAttrCall fast arm -> dict_get_terminal | dict_get_terminal + B1 i64 arm (LANDED) | get_i64_raw_arm (LANDED) | none — already terminal-routed; add str-key arm |
| iter `for k in d` | iter.rs DictCursor -> next_key | ForNext inlined DictCursor arm -> next_key | next_key cursor | next_key_raw / raw pull (LANDED) | none — already raw-pull |
| update `d.update(m)` | builtins_modules.rs:34428 pydict update -> insert_many_hashed FB2 (dict arg) | same face | FB2 bulk face | insert_many_hashed (LANDED) | none — verify mapping/kwargs arms keep per-store |
| setdefault/pop/clear/items/keys/values views | methods.rs call_method arms | same | per-face | existing faces | none — not hot; no lever |

RULE: every op's default route must terminate in a dict.rs terminal that
is byte-exact-gated and kill-switchable. Ops whose only remaining cost is
loop dispatch (iter) get an honest-negative classification, not a
forced re-route.

## 2. The three levers (design)

### R1 — getitem str-key inline arm (bytecode + tree), kill-switch APX_DICT_ROUTE_GET_STR

The p09 domain is int-keyed, but the getitem 32k row and every
stdlib/vendor loop carry str keys (`os.environ`, `_DICT[name]` shapes).
Today a (Dict, Str) getitem pays: `subscript_key` Key mint (a String
clone for Key::Name), `ops::hash` (str_key_hash over the full payload),
then `probe_safe`'s per-candidate values_eq str compare. The dict.rs
`get_str_decidable`/`probe_str_decidable` family (surrogate-safe: no
as_str at the boundary, per the always-on PyString rule) answers with an
intern-address compare first and a bounded payload hash only on
address-miss. Route: in bytecode_interp's Subscript arm, add a
`(Value::Dict(d), Value::Str(ks))` inline arm calling
`d.get_str_decidable(payload)` — abstain (non-ASCII-undecidable, Obj
entry class, contended lock) falls to the generic hop verbatim. Same arm
in the tree Subscript seam (interp.rs Expr::Subscript) behind the same
kill-switch. Miss raises the identical KeyError payload (the key object),
byte-exact by construction.

### R2 — BuildDict bulk-face flush, kill-switch APX_DICT_ROUTE_BULKBUILD

`Instr::BuildDict(count)` pops 2*count values and runs per-pair
`dict.set` (per-pair hash + probe + epoch). Buffer the pairs into
`Vec<(Value, Value, i64)>` (hash each key once via `PyDict::hash_key` —
the SAME function set() runs internally; a hash failure mints the V043
TypeError IMMEDIATELY at buffer time, the same raise point the old
per-pair loop had — the old loop raised on the FIRST unhashable key
after storing the preceding pairs into `d` and DISCARDING them; the
buffered path raises before ANY store, which is OBSERVABLE only for a
dict display whose key list changes during evaluation — impossible:
display keys are all evaluated before BuildDict executes, there is no
user code between the pops and the flush). Flush through
`insert_many_hashed` (FB2: one lock, one entries.reserve, one epoch
bump, first-key-kept + dup-overwrite + insertion order — the landed
S-01-21/23 contract). This is the exact semantics-delta analysis FB2
itself landed with for pydict.update (errors discarded -> skip; here
errors RAISE at the same observable point). Kill-switch reverts to the
verbatim per-pair loop.

### R3 — tree-tier getitem i64 arm (route parity), kill-switch APX_DICT_BC_I64 (shared)

The tree Expr::Subscript seam (interp.rs:5063 -> methods::subscript_get)
does not carry the i64-band arm the bytecode loop has (A1 landed
bytecode-only). Under PA-lite the bench rows promote anyway, but any
non-promotable caller (module-level code, comprehension bodies via
run_comp, cold paths) still pays the generic probe with per-candidate
BigUint deep clones. Add the SAME (Dict, i64-band Int) inline arm in
methods::subscript_get's Dict arm ahead of ops::hash, riding the
existing APX_DICT_BC_I64 knob (same A/B surface as A1/B1 — one shared
kill-switch family) with the identical tri-state replay contract.

NOT-ROUTED (documented honest negatives, per the map):
- iter: cursor pull is already raw; the row is loop dispatch floor.
- del: pop terminal has no raw arm and del is not a p09 row; parity holds.
- build row: default route is the tree comp riding FB2 already; the
  BC-route comp store (R2 helps only the display/BC shapes) stays
  slower than the tree comp until gh #359 FB1 comp opcodes — out of scope.

## 3. Gates (every dict path touched)

dict_build_region 11/11, dict_cursor 12/12, dict_smi_terminal 11/11,
dict_store_raw 9/9, dict-virtual family 101/101 (get_seam, prefix_subscript,
rawpull_nondict, gh266, gh358_autopromote, gh359_w2_views_bulk,
gh383_dict_wrap, iter_i64, issue172), classes_differential 37/37,
gc 10/10, stdlib_modules 60/60, facenames_tiny 15/15.

Byte-exact spot probes: KeyError payload on Str-key miss (repr form),
getitem Big-key miss (raw key payload), BuildDict unhashable key
(TypeError text + partial-store visibility), insertion order after
dup-key display, True==1 abstain replays, gh383 wrap differential
(subclass routes unchanged).

## 4. Measurement protocol

Median-of-3 paired legs (CPython 3.14.7 same-session), p09 48KiB row
shape, release binary, fence-routed, per-row vs the cefc78c2 baseline
re-measured in the SAME session. Load recorded per leg; load >8 legs are
tagged and the verdict row re-taken in a quiet window when one appears.
Kill-switch A/B per route isolates a regression to its lever
(APX_DICT_ROUTE_GET_STR=0 / APX_DICT_ROUTE_BULKBUILD=0 /
APX_DICT_BC_I64=0).

## 5. Verdict rule

A route flips ON only if: all gates green AND byte-exact probes pass AND
the route's A/B shows no row regression. getitem/get are the owner-bar
rows: if the tier-route lift does not carry them past 1.0x, the honest
verdict says so with the route map + measurements as the evidence, and
the rows stay open with the remaining wall named (loop dispatch floor:
182ns tree / 91ns bytecode / 13.7ns CPython on the no-dict control).
