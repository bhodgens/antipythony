# L11 — Per-Code-Object Cell-Slot Arena (design doc, memperf M3)

Status: DESIGN ONLY — no code change in wave M3. The deliverable is this
document. Owner of the follow-up implementation leaf: memperf wave M4+.

## 1. Problem statement

`Frame` carries two `HashMap<String, CellSlot>` per instance
(crates/ap-run/src/frame.rs:73-75):

```rust
pub my_cells:  HashMap<String, CellSlot>,  // cells this scope owns
pub free_cells: HashMap<String, CellSlot>, // cells captured from enclosing scopes
```

Each `CellSlot` is a newtype over
`Arc<RefCell<Option<Value>>>` (cell_slot.rs). The measured residual
(bughunt 2026-11-06, re-confirmed in the memperf consolidated audit):
closure-carrying nested defs in hot loops cost ~3 MB per 1k calls. The
components per call frame:

- 2 × `HashMap` header + table alloc (even for 1-2 cells, a std HashMap
  allocates its control/data buffer; RandomState hashing per lookup),
- 2 × `String` key per entry (the name, e.g. `acc`, cloned out of the
  scope classification),
- 1 × `CellSlotHandle` outer struct + 1 × `Arc<RefCell<Option<Value>>>`
  (2 heap objects) per cell,
- plus `free_cells` cloning the parent's map wholesale in
  `Frame::new_child` / `new_class` (`parent.my_cells.clone()`), so a
  comprehension inside a loop re-allocates the whole set per iteration.

For a hot `def maker(): acc=[]; def step(i): ...; return step` loop
(1k calls), that is 1k × (several allocations + Arc traffic) ≈ 3 MB
RSS growth against a flat-reference-frame baseline.

## 2. Existing state (what M1/M2 already did — do not re-touch)

- `DeclaredNames` (Arc-shared declared globals/nonlocals sets) removed
  two HashSet rebuilds per call (A6).
- `Frame::new_child` links the parent instead of snapshotting bound
  locals (A6); only `free_cells = parent.my_cells.clone()` remains.
- `MODULE_FRAME_CELLS` already demonstrates the shared-table pattern for
  module frames: cells pre-created once, keyed `(frame_id, name)` in a
  RuntimeState table, consulted by closure wiring at call time (T1-d).

## 3. Proposed design: per-code-object cell-slot arena

### 3.1 Arena identity and shape

One arena per CODE OBJECT (scope path + defining module), not per call:

```rust
pub struct CellArena {
    /// Slot i holds the cell for NAMES[i]. Allocation-free reads.
    slots: Vec<CellSlot>,
    /// name -> slot index, built once from the scope classification.
    /// (Read-mostly; RwLock only for the lazy-init race.)
    index: RwLock<HashMap<&'static str, usize>>,  // interned name keys
}
```

- Keyed in a process-global registry by
  `(defining_module_id, scope_path)` — the same identity the scope
  classification already uses (`ScopeInfoModule` is `&'static`; the
  arena can live beside it or ride `FnEntry`, which is Arc-shared and
  built once per code object already).
- `FnEntry` gains `cell_arena: OnceLock<Arc<CellArena>>`; `bind_params`
  initializes it on first call instead of building two fresh HashMaps.

### 3.2 Frame representation

`Frame` replaces the two HashMaps with:

```rust
pub my_cells:  Option<Arc<CellArena>>,  // None for cell-less frames (common)
pub free_wiring: SmallVec<(u32 /*slot idx*/, CellSlot)>, // or a second arena ref
```

- Frames whose scope has no cells (the majority: leaf functions, module
  frames) carry `None` — zero HashMap, zero String, zero Arc per call.
  This is the bulk of the 3 MB/1k win: today every frame pays for two
  empty-ish HashMaps regardless.
- Frames with cells keep one Arc bump to the shared arena (one pointer
  clone, no per-call re-build). Cell storage itself is SHARED across
  calls of the same code object today only via `my_cells` re-mint;
  the arena makes the *slot index space* shared while each call still
  owns its VALUES — see 3.3 for the lifetime contract.
- `free_cells` becomes an offset list into the DEFINING frame's arena
  (the wiring already consults `defining.my_cells.get(name)`; it becomes
  `defining_arena.slot_of(name)` + one `CellSlot` clone into a small
  fixed-size vec — typically 1-3 entries, no HashMap).

### 3.3 Lifetime / ownership analysis (the hard part)

Current semantics: every call mints FRESH cells for `my_cells` (per-call
value storage). Two live calls of the same function do NOT share cell
values today; a closure escaping its maker pins its maker frame's cells
through `free_cells` Arc handles.

Arena design must preserve exactly that:

- `CellArena.slots` are created per CALL, not per code object: the arena
  is the INDEX (name→slot), while the slot Vec is per-frame. Two options:
  1. **Per-frame slots, shared index** (recommended): `CellArena` holds
     only `index` + `n_slots`; each frame allocates a `Vec<CellSlot>` of
     `n_slots` (one contiguous alloc, no per-cell Arc/RefCell pair until
     written — see below). This keeps call isolation exactly as today.
  2. Shared slots + copy-on-write: rejected — cross-call aliasing bugs
     (a generator suspended across calls would see the other call's
     cell values) violate the current contract for zero extra win.
- **Value storage:** replace `Arc<RefCell<Option<Value>>>` with an arena
  entry enum: `Empty | Bound(Value) | Escaped(CellSlotHandle)`. Fast path
  stores the Value inline in the arena Vec (no Arc, no RefCell alloc);
  when a closure captures the cell (`free_cells` wiring, `__closure__`
  surface, or cell escape through `defining_frames`), the entry promotes
  IN PLACE to `Escaped(handle)` — minting the Arc/RefCell pair once, at
  escape time. Reads/writes after promotion go through the handle, so an
  escaped cell keeps today's shared-mutation semantics bit-exact.
- **Frame drop:** a frame whose cells never escaped drops one Vec (and
  the inline Values) — no per-cell deallocation churn. A frame with
  escaped cells: the handles live in the closures (already Arc), the
  frame's Vec drops the un-escaped remainder. No GC hazard: `Value`s
  inside the arena are GC roots exactly like today's `RefCell` contents
  — the frame is already a root-scanned object; the arena Vec rides the
  frame, so the root scan needs zero new logic (verify against
  ap-gc/rootscan.rs frame walk in the impl leaf).
- **Generators/coroutines:** `GenFrame::Live` pins its frame for the
  suspension window (already true); arena cells ride the pinned frame —
  unchanged.
- **`Frame::new_child` / `new_class`:** today `free_cells =
  parent.my_cells.clone()` (whole-map clone per comp execution). Under
  the arena the child stores `parent_arena_ref` + the same small offset
  list — one Arc clone + one SmallVec, allocation-free per iteration.

### 3.4 Byte-exactness invariants the impl leaf must hold

1. Closure capture identity: two closures capturing the same cell of one
   call must observe each other's writes (probe: `maker()` returning two
   incs over one `acc`).
2. Cross-call isolation: two calls of the same maker get independent
   `acc` lists.
3. `del cellvar` inside the owning scope: entry → `Empty`, later reads
   raise UnboundLocalError (F9 semantics; the current code clears the
   RefCell to None — same shape).
4. `__closure__` / cell inspection surfaces (interp.rs:16241-16260 walk
   `df.my_cells`/`free_cells`) must keep resolving name→cell through the
   arena index.
5. Nonlocal write-through (`store_name` nonlocal arm) and the module
   `MODULE_FRAME_CELLS` path keep working; module frames may migrate to
   arenas later or stay as-is (they are already amortized).
6. jit_hook slot sync-back (`frame.has_binding`, jit_hook.rs:1131) must
   see escaped-cell handles identically.

### 3.5 Migration sketch (phased)

- **Phase 1 (index only):** add `CellArena` with `slot_of(name)`; keep
  the frame HashMaps but replace their String keys with the arena's
  interned name handles. Zero semantics change; kills the per-call String
  allocs. Gate: closure differential probes + ap-run suite.
- **Phase 2 (inline storage):** frame cell maps become
  `Option<Arc<CellFrameCells>>` with the `Empty|Bound|Escaped` entry
  enum; escape-time promotion in `bind_params`' free-wiring loop,
  `__closure__` surfacing, and the defining-frame consult sites. This is
  the bulk RSS win. Gate: the 3.4 probes + gen/pytest slices.
- **Phase 3 (child frames):** `new_child`/`new_class` stop cloning the
  parent map; store arena ref + offset list. Gate: comprehension-in-loop
  RSS probe (the 3 MB/1k repro) + corpus.

### 3.6 Expected effect

- Cell-less frames: 2 HashMap headers + control buffers + 2 empty map
  allocs per call → 0 (majority of frames).
- Cell-ful frames: per-call 2 maps + 2 Strings/cell + 2 heap objects/cell
  → 1 contiguous Vec + inline Values; Arc/RefCell minted only on escape.
- Comprehension-in-loop: per-iteration whole-map clone → Arc bump.
- Combined target: the ~3 MB/1k closure residual → flat (byte-identical
  behavior verified per 3.4).

### 3.7 Risks / open questions

- `unsafe impl Send/Sync` on `CellSlotHandle` (cell_slot.rs) is documented
  against the table-lock protocol; inline Values in the arena ride the
  frame (already Send+Sync through Arc<Frame>) — re-check the 02.09
  marker contract at impl time.
- `Frame::lookup` cell fast paths and the JIT's slot sync read cell maps
  in ~10 sites; Phase 2 is the only wide-touch step (mechanical).
- Arena registry growth: one entry per code object — bounded by program
  size (same shape as the scope tables already leaked `&'static`).
- Phase-2 promotion must be idempotent under re-entrant wiring (a cell
  captured by two nested defs promotes once; second promotion finds
  `Escaped` and clones the handle).
