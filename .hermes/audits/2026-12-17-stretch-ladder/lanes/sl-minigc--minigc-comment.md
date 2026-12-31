# Battery fix lane sl-minigc — comment drafts for gh #474 / #478 / #479

Branch: sl/sl-minigc (worktree /Volumes/tmp/apwt/sl-minigc), base 05f9b0d7.
All three legs now PASS byte-exact against the committed CPython-3.14.7
oracle pins; their rows are removed from `known_red_reason` in
scripts/ce-s1-battery.sh (battery: 22→27 enforcing, 0 blocking FAIL, 6
remaining expected-red untouched).

Root cause is ONE family: the CE export faces borrowed a layout-BLOCK
face's CPython head word (+0x10: PyASCIIObject `length`, PyDictObject
`ma_used`, PyListObject `ob_size`) as a `PayloadSlot` RwLock. std's queue
RwLock then either parked forever on a garbage state word (HANG/wedge) or
corrupted the block on unlock (SIGSEGV inside
`std::sys::sync::rwlock::queue::RwLock::unlock_queue`, EXC_BAD_ACCESS
address=0x8 — confirmed via `sample` + lldb).

---

## gh #474 (leg longgc) — PyLong_Export(str) wedge  [FIXED]

**Repro (from the leg driver):** `m.export_compact("not an int")` — rc=124,
worker thread parked:
`PyLong_Export → expect_int → int_parts → PayloadSlot::borrow →
RwLock::lock_contended → _dispatch_sema4_wait` (867/867 samples).

**Root cause:** `from_value(Value::Str)` mints the layout-backed str BLOCK
(`mint_layout_str`); its +0x10 word is the unicode `length`, not a
PayloadSlot. `int_parts`/`type_name_of` (exports_long_gc.rs) deref'd the
block start as a CeObject and read-locked the garbage RwLock word →
permanent park. Same path made the later `PyList_SetSlice` (drop_live)
write arm SIGSEGV once the process survived (two shapes, one family).

**Fix (crates/ap-ce/src):**
- New gate `exports_pyfunc::is_non_ce_layout_block(h)` — the exact
  bump_refcnt/ce_xdecrec no-op population (str/module/func/funcrec/tuple/
  list/dict blocks + heaptype).
- `int_parts`: block faces → `None` (never an int; no borrow).
- `type_name_of`: str block → `"str"`, Py_None singleton → `"NoneType"`
  (oracle X3 text), other blocks → `"object"`.
- `exports_containers::sync_list_items` (new shared write-back face):
  LIST-BLOCK receivers route through the registry cell + ob_size word
  (the t5-addloop/gh #420 pattern); PyList_SetSlice/Extend/Clear/Sort/
  Reverse/SetItem plain tails now use it instead of `payload.borrow_mut()`
  on block words. `list_items_of`/`dict_of` gained the block gate.

**RED pin added:** `delitem_probe` in longgc.c + `DI (0, -1, 1, 2)` row in
longgc_driver.py — valid del on the C-side list block = 0, OOB del =
(-1, IndexError set), size follows. Row oracle-verified against a live
CPython 3.14.7 twin compile (identical both arms). Pin file extended with
the proven row.

---

## gh #478 (leg t5r4w2) — PyMapping_Keys on plain dict HANG  [FIXED]

**Repro:** `probe2` — `PyDict_New()` + `PyMapping_Keys(d)`; rc=124, zero
rows flushed (worker parked in the same lock_contended queue; PyDict_New
mints the DICT-BLOCK face — ma_used@0x10 borrowed as an RwLock).

**Fix (crates/ap-ce/src/exports_t5r4.rs):** `PyMapping_Keys` routes the
dict case through the block-aware `dict_of` gate (published as
`exports_containers::dict_of_pub`) → forwards to `PyDict_Keys` (which was
already block-correct); the raw `payload.borrow()` is_dict probe now runs
only for non-block handles. Non-mapping block faces skip the borrow and
ride the generic `.keys()` attr route (CPython answers AttributeError —
value_of/to_value were already block-aware).

**RED pin added:** `probe11` in t5r4w2.c + row in t5r4w2_driver.py:
`PyMapping_Keys` on str and list BLOCK receivers must answer
NULL + error set, never hang:
`M3 keys_str_null=1 keys_str_err=1 keys_list_null=1 keys_list_err=1`
(oracle-verified, byte-identical on both arms).

---

## gh #479 (leg t5r4w3) — PySequence_DelItem SIGSEGV  [FIXED]

**Repro:** `probe5` — `PyList_New(3)` + `PySequence_DelItem(lst, 0)` then
OOB `DelItem(lst, 9)`; rc=139, EXC_BAD_ACCESS at
`RwLock::unlock_queue+76` (the is_list fast-path borrowed the list
BLOCK's ob_size word as a PayloadSlot, then the borrow_mut arm wrote
drop-glue over block words — the gh #420 list-block family).

**Fix (crates/ap-ce/src/exports_t5r4.rs):** `PySequence_DelItem` gained the
LIST-BLOCK route (registry-cell items via `pylist_block_items`/
`pylist_block_replace` + ob_size sync; the is_list payload probe is
block-gated). OOB answers the CPython dialect: -1 + IndexError set —
never a signal exit (the crash legs are CI-blocking-class: signal exits
break the dual-arm contract outright).

**RED pin:** the leg's committed probe5 row `S3 after_del=[20, 30]
del_oob=-1 err=1` now passes byte-exact (no driver change needed; the
longgc `delitem_probe` row cross-pins the same shape on the sibling leg).

---

## Gate results (debug + release bins, /Volumes/tmp/aptarget/sl-minigc)

- ap-ce release unit battery: **185 passed / 0 failed** (= baseline).
- Full ce-s1 battery: **27 passed, 0 failed, 6 expected-red** (was
  22/0/10 at triage; longgc+t5r4w2+t5r4w3 joined the enforcing set).
- Dual-arm byte-exact vs /opt/homebrew/bin/python3.14 (3.14.7): longgc and
  t5r4w2 full drivers diff clean (NEW rows oracle-proven via twin
  compile; t5r4w3 pin unchanged and passing).
- t5 families re-run (containers faces touched): t5_npband 10/10,
  t5_entries 9/9, t5_addtype 10/10, gh454_ce_kwargs 9/9,
  ast_getattr_fence 13/13 (after building the ap-run-probe helper).
- cargo fmt clean; unsafe-ratchet clippy count back to baseline (143);
  `unsafe_report.sh --diff` flags the new unsafe blocks — every one
  carries a SAFETY: story (block-face gate proven by the mint registry).

## Files changed
- crates/ap-ce/src/exports_pyfunc.rs (is_non_ce_layout_block gate)
- crates/ap-ce/src/exports_long_gc.rs (int_parts/type_name_of block guards)
- crates/ap-ce/src/exports_containers.rs (dict_of/list_items_of gates,
  sync_list_items face, dict_of_pub)
- crates/ap-ce/src/exports_t5r4.rs (PyMapping_Keys routing,
  PySequence_DelItem block route)
- tests/ce-s1/{longgc.c,longgc_driver.py,t5r4w2.c,t5r4w2_driver.py}
  (+ 2 oracle pins extended with proven rows)
- scripts/ce-s1-battery.sh (3 rows removed from known_red_reason)
