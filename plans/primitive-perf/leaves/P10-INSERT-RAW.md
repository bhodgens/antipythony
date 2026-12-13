# Leaf: parse-local uncontended insert fast path for json.loads (priced nursery follow-up)

Owner-approved (gh #191 comment 7431821394, item 2). Prerequisites landed:
nursery (e693388f), uncontended insert (311f39df), interned keys (a9ed1b53).
Rows: json.loads 48KiB = 51% of CPython, 1MiB = 68%.

## Problem

The uncontended-insert leaf added `ParseLocalDict` (bit-exact table
shape, zero Arc bumps, no Mutex) but kept the per-insert `probe_safe` +
value-clone share. The nursery report prices the remaining insert cost
at ~10-25ns/insert of lock+probe that a parse-local insert API removes.

## Scope

1. **Parse-local insert API**: `ParseLocalDict::insert_raw(key, value)` —
   builds the dict's index table + entry vec directly (no probe, no
   Mutex, no replay), keys guaranteed unique-by-interning (the intern
   pool dedupes), values moved in without Arc bump.
2. **Scanner integration**: wire into the same object-insert site the
   nursery leaf rewired (builtins_modules.rs parse_object/finish_object).
3. **Dup-key last-wins**: interned keys make duplicate detection an
   address compare (same handle = same key) — last-wins is exact.
4. **APX_JSON_NURSERY composability**: fast path works with and without
   the nursery flag (the nursery acts at the seal; insert_raw is
   orthogonal).
5. **Escape-heavy keys**: keys with escapes still go through the
   decode path (the intern pool keys on post-decode bytes), so the
   fast path covers the escape-free majority.

## Priced projection

+0.15-0.25 on the loads ratios (the nursery report's own number for
exactly this lever). 48KiB 0.51 → 0.66-0.76x; 1MiB 0.68 → 0.83-0.93x.
Crossing 1.0x needs the tier-1 dispatch work beyond this leaf.

## Gates

- fix_json 146/146 all modes (default / NURSERY=0 / NURSERY=1 forced)
- smoke byte-identical vs CPython 3.14.7 (dup-keys last-wins,
  unicode/surrogate keys, escaped keys, 100k-key wide object)
- ap-obj dict suite 92/0, ap-gc 41/0, ap-run serial full battery
- 3-run medians on loads rows, load <10
- Commit pathspec-explicit

## Honest-risk register

- The interned-key handle sharing means the dict's key storage holds
  ONE PyString per distinct key — CPython-identical (CPython also
  interns JSON object keys), so no divergence risk.
- The ParseLocalDict table-shape invariant (bit-identical to growth
  path) is the correctness contract — the uncontended-insert leaf's
  unit tests own it.
