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

### R1 — getitem str-key terminal route — MEASURED, REGRESSED, RETIRED

Built both candidate terminals and measured with interleaved same-binary
A/B (kill-switch legs), median-of-3+, load ~12 (contaminated but paired):
(a) `get_str_decidable` arm, (b) the mono-key `probe_cache_get_hashed`
route the JIT get seam rides. Both REGRESSED the str lane:
str_getitem 0.886x, str_get 0.893x (v2); 0.976x/0.950x (v1) — consistent
across distinct-key and the mono-cache's served repeated-key shapes.
Root cause: the generic body is already the cheapest landed route for
Str queries (py_hash's on-object cached hash + ONE guard-safe probe);
each terminal adds machinery the probe doesn't need (&str memo HashMap
lookup / ladder tick + stamp + row-miss double-walk), and the mono row
serves only REPEATED keys — still slower there because the cache-miss
path pays the ladder twice. Route verdict per the brief's honest-negative
rule: KEPT TREE, arm removed, knob removed (no dead code). Residual
str-row gap = the bytecode opcode -> subscript_get hop (emitter-scale
inline work, PC campaign class).

### R2 — BuildDict bulk-face flush, kill-switch APX_DICT_ROUTE_BULKBUILD (LANDED, measured ON)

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

## 6. FINAL VERDICT (measured 2026-12-13, interleaved same-binary A/B legs, load 12-16 tagged)

Routes landed on this branch (01d24e70 + the R1 retirement commit):

- **R2 BuildDict bulk-face flush: LANDED, ON** (kill-switch
  APX_DICT_ROUTE_BULKBUILD). Display-build A/B (same binary, 6 legs):
  kill-off 2410µs -> on 1944µs = **1.24x lane lift** on the display shape.
  The p09 dict.build row itself rides the tree-comp FB2 route and moved
  2676->2678µs (noise; row unchanged — its default route never touches
  the BuildDict opcode).
- **R3 tree-tier i64 getitem parity: LANDED, ON** (rides APX_DICT_BC_I64).
  Byte-identical semantics with the landed bytecode A1 arm (same
  terminal, same tri-state replay); lifts every non-promoted int-key
  getitem caller. Row-level: p09 getitem already promotes (PA-lite), so
  the row is unchanged by construction (3198->3269µs, within load noise).
- **R1 str-key terminal route: BUILT, MEASURED, REGRESSED, RETIRED.**
  Both terminals (get_str_decidable; the mono-key probe_cache_get_hashed
  JIT-seam route) ran 0.886-0.902x vs the generic body across 12+
  interleaved legs on every str shape including the mono-cache's served
  repeated-key shape. The generic body (on-object cached py_hash + one
  guard-safe probe) is already the cheapest landed Str route. Arm and
  knob REMOVED; verdict note in methods::subscript_get.

p09 48KiB rows, median-of-3 paired legs vs CPython 3.14.7 (base =
cefc78c2 binary, same session, load 12-16 on every leg — TABLE IS
LOAD-CONTAMINATED; ratios match the dict-floor quiet-window shape):

| row | CPython | before (base) | after (tier-route) | before ratio | after ratio |
|---|---|---|---|---|---|
| dict.build | ~603µs | 2676µs | 2566µs | 0.225x | 0.224x |
| dict.get | ~1050µs | 4057µs | 3897µs | 0.248x | 0.245x |
| dict.getitem | ~1090µs | 3198µs | 3147µs | 0.325x | 0.29x |
| dict.iter | ~458µs | 1907µs | 1836µs | 0.241x | 0.243x |

Str-key / display / contains / update supplementary rows (same protocol):

| row | CPython | before | after | ratio |
|---|---|---|---|---|
| dict.str_getitem | ~1273µs | — | 4798µs | 0.27x |
| dict.str_get | ~1427µs | — | 5572µs | 0.26x |
| dict.contains | ~1225µs | — | 4106µs | 0.30x |
| dict.display_build | ~334µs | 2410µs (kill-off) | 1944µs | 0.17x |
| dict.int_update | ~1922µs | — | 4218µs | 0.46x |

**The owner bar (MUST exceed 1x CPython) is NOT met on any dict row.**
The tier-route ruling's premise ("~4x lift, zero code change — route all
dict ops through the bytecode terminal") does not survive contact with
this tip: the p09 rows ALREADY route through the bytecode terminals
under PA-lite (promos=5-6, execs=19-25, fallbacks=0 verified) — the ~4x
was tree-vs-bytecode DISPATCH, already captured when PA-lite landed.
The remaining per-row share is the bytecode loop's own dispatch floor
(91ns/op vs CPython 13.7ns on the no-dict control — 6.6x BEFORE any
dict work) plus per-op dict seam residue (~13-19ns vs CPython ~8ns at
the bytecode tier, W1's own numbers). The route map above is the
authoritative inventory: every dict op's default route now terminates
in a dict.rs terminal or is documented as loop-dispatch floor.

Measured levers this leaf: R2 +1.24x on the display-build lane (landed),
R3 semantic parity for tree callers (landed), R1 honest negative with
the terminal inventory and root cause (retired). Byte-exactness held:
27-probe battery byte-identical vs CPython 3.14.7; the battery CAUGHT a
pre-existing Class-S V043 divergence through the STORE route and the
tree DISPLAY (outer-type-named-twice instead of the tuple's inner scan;
landed on dict-floor cefc78c2 with C1) — fixed, V043 pin now byte-exact.
All 16 gate suites green on the final binary (dict core 43/43, dict
virtual family 101/101, classes 37/37, gc 10/10, stdlib_modules 60/60,
facenames_tiny 15/15).

KNOWN DIVERGENCE (pre-existing, documented, out of scope): NaN
distinct-object dict lookup — CPython raises KeyError (identity-based
lookup since 3.10); antipythony answers the value (HASH_NAN=0 +
values_eq NaN!=NaN per the S-01-37 deterministic-masking decision,
V053-pinned). Reproduces identically on every available binary
(fx-dictfloor, fx365b, fx366, fx390, landing-wave). Filed as a note,
not fixed here.

