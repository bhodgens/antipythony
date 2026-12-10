
# Tier-1 Stage A: specialized dict subscript helper + Subscript feedback site
(perf-p09-tier1a, feasibility-study leaf L1, base 9be8285d)

## Verdict: LANDED, byte-exact, gates green. Row win is real but bounded —
the dispatch walk is gone; the remaining cost is the helper body
(mutex + Value clones + probe chain), which is Stage C territory.

## What landed (5 files, +274/-21)
- feedback.rs: `TypeTag::Dict = 6`; `TypeTag::of` classifies Value::Dict.
- clif.rs: `SiteKind::Subscript` in `specializable()`; Subscript emit arm
  passes the slot id (`apjit_h_subscript` ABI slot+obj+idx+dst); helper
  tables register `apjit_h_subscript_dict` (declared, never emitted).
- runtime.rs: snapshot-keyed dispatch in `h_subscript` — a MONO
  (Dict,IntI64|Str) cell routes to `h_subscript_dict`; the specialized
  reader is installed by ap-run via `set_host_subscript_dict` and read
  through a lock-free AtomicU64 mirror (ONE Acquire load per dispatch —
  the "no fn-pointer RwLock per call" requirement). Recording on the
  generic path feeds the cell; dispatch counters exported
  (`subscript_dispatch_stats` -> [SUBSCRIPT-DISPATCH] line under
  APX_TIER_STATS).
- jit_hook.rs: installs the dict-specialized reader (py_hash once ->
  V053 NaN identity scan -> get_hashed; KeyError via the identical
  ExceptionValue::py_str rendering — byte-exact vs subscript_get).
- methods.rs: `key_type_name`/`first_unhashable_type` pub (closure use).

## Region eligibility: UNCHANGED. Subscript/StoreSubscript stay
region-ineligible (region.rs untouched) — Stage B owns that.

## Gates (release, this tree)
- ic_invalidation 17/0, tier_seam 12/0, issue172_dict 13/0, risk4 11/0,
  bughunt_interpfix 18/0, tierup_race_stress 10/0
- ap-codegen-native 117/0; ap-run 390 passed (1 flaky issue179 failure
  reproduced on the CLEAN base tree — harness reference-capture flake,
  not product)
- Byte-exact: JIT'd dict reads (int/str keys), KeyError repr text for
  7 key types, unhashable TypeError faces — all identical to
  CPython 3.14.7 under APX_TIER=jit AND tree (differential probes
  /tmp/tier1a/*: sub_probe, keyerr_jit, unhash_nested)
- fmt clean on the touched crates

## Numbers (3-run medians, 32k keys, CPython 3.14.7 = /opt/homebrew/bin/python3.14 3.14.7)
Bench rows (tests/bench/primitive/probes/p09_dict.py, 32k fixed workloads):
- dict.getitem_32k: 0.096x -> 0.101x CPython
- dict.get_32k:     0.110x -> 0.112x
- dict.build_32k:   0.208x -> 0.209x
- dict.iter_32k:    0.269x -> 0.272x

IMPORTANT methodology finding: the bench's get/getitem rows lower-reject
(`hit += 1` AugAssign is Unsupported in cfg::lower_fn) — those rows run
pure tree-walk (compiles=0 fallbacks=7), so Stage A cannot move them.
The JIT-REACHABLE getitem shape (c = c + d[i], no AugAssign) measures:
- tree-walk 12.07ms -> JIT+dict_helper 6.65ms = 1.82x (the walk removal,
  matching the study's dict.build twin precedent)
- vs CPython 0.189x (row-equivalent ~0.19x, better than the study's
  0.2-0.45x hoped band's lower edge for getitem; str-key shape 0.14x)

Dispatch counts (probe proof): dict_helper=191999 generic=1 on the
JIT'd getitem loop — the specialized path takes over after ONE generic
warmup observation per site, exactly the design.

Per-element cost attribution (32000-elem loops, medians):
- loop floor (i+=1, JIT):        93 ns/elem (CPython 14)
- dict getitem int-key (JIT):   +76 ns/elem (CPython ~18)
- dict getitem str-key (JIT):  +118 ns/elem (CPython ~12)
- list getitem (generic seam):  +70 ns/elem
The ~76ns helper body = std Mutex lock on dict state + 2-3 Arc bumps
(Value clones mandated by the boxed ABI) + probe_safe's per-entry
discriminant chain. Squeezing that (dict-ptr caching in the feedback
cell's `extra` word, version-guarded lock-free reads, clone-free
queries) is the Stage C lever — the seams this leaf built (slot id in
the helper ABI, the cell's extra word still reserved, the lock-free
dispatch) are exactly its prerequisites.

## Honest gaps / follow-ups
1. Bench rows get/getitem/build would only move if the harness (or
   cfg) handles AugAssign — a small cfg leaf, independently valuable.
2. dict.build shows nothing here because StoreSubscript still routes
   through the generic set-seam; a `set_hashed` specialized store is
   the natural Stage A.5 (same pattern, methods::subscript_set dict arm).
3. The helper body cost (above) is the real remaining dict gap.
4. issue179_del_routing flake + fix_pass/tierup helper-bin STALENESS
   gate are pre-existing harness friction (gh #71 family), reproduced
   on clean base.
