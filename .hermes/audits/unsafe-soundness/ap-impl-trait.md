# Audit: standalone `unsafe impl` / `unsafe trait` sites (impl/trait sheet)

READ-ONLY audit of the 39-site impl/trait sheet. Every site verified against the
actual struct definition (interior fields enumerated) and the concurrency paths in
`ap-run/threading.rs`, `ap-run/scheduler.rs`, `ap-run/frame.rs` (post-02.09b, GIL
deleted), and `ap-codegen-native/tierup.rs`.

## Count note (sheet vs. grep)
- The sheet claims 39 sites. A live `grep -rn 'unsafe impl'` (comment-filtered) over the
  three crates finds **39 real `unsafe impl` lines**: markers.rs 14, lxml 8, threading 4,
  send_value 2, generators 2, frame 2, cell_slot 2, aot_runtime 2, tierup 3.
- The sheet's ap-obj/ap-run per-file breakdown is off by composition (not total): it lists
  `int.rs:126` and `gcsupport.rs:1863` as "sites", but both are `//` **comment** lines that
  merely *mention* "unsafe impl" (the int.rs CONTRACT block and the retired `GilSendCarrier`
  tombstone), while `markers.rs` actually has **14** marker lines (the sheet said 13). The two
  errors cancel, so the sheet's 39 total matches the 39 real markers exactly.
- These 2 comment lines (int.rs:126, gcsupport.rs:1863) are documented below as non-sites
  (they owe no proof); the 39 real markers each get a verdict.

## Verdicts

### ap-obj/src/markers.rs:23 [impl]
claim: "interior state is two atomic idempotent caches (hash normalized -1=>-2 and the
converted-entry cache) whose same-value races are benign by construction — Sync is proven
for this type, not just staged."
check: `PyString { repr: StrRepr, cached_len: AtomicUsize, cached_hash: AtomicI64 }`
(value.rs:213). `StrRepr` = `Ascii(Box<str>)|Unicode(Box<str>)` — both immutable; the only
mutable interior is two `AtomicUsize/AtomicI64` caches. A same-value write race on an
Atomic is benign; no non-atomic interior field exists.
verdict: SOUND
(fix: n/a — interior is fully atomic; Sync holds by type-system inspection.)

### ap-obj/src/markers.rs:25 [impl]
claim: (same as above, Sync)
check: same struct; `AtomicUsize/AtomicI64` are Sync; `StrRepr` immutable. No RefCell/Cell.
verdict: SOUND

### ap-obj/src/markers.rs:31 [impl]
claim: "the payload Vec<Value> is fixed at construction and never mutated afterward, so
cross-thread shared access is read-only over immutable data (audit entry 30)."
check: `Tuple(pub Vec<Value>)` (value.rs:383). The Vec is fixed; each element is a
`Gc<PyX>` (Arc handle). Tuple carries no interior-mutability fields of its own — its
Sync delegates to the payload types' Sync markers (all machine-enforced except PyList).
No new race introduced by Tuple itself.
verdict: SOUND
(note: inherits PyList's NEEDS-PROOF for the `List(Gc<PyList>)` payload element; the
marker on Tuple is not itself weak.)

### ap-obj/src/markers.rs:33 [impl]
claim: (same as markers.rs:31, Sync)
check: same.
verdict: SOUND

### ap-obj/src/markers.rs:40 [impl]
claim: "all interior mutability lives in RefCell/Mutex fields that the no-GIL
worker-serialization protocol keeps from concurrent borrows (02.09a P4/P5 staged markers)."
check: `PyObject` (object.rs:73) fields — after 02.09b decision-2, the "RefCell" fields
were CONVERTED to real `Mutex`/`RwLock`: 13 `Mutex<Option/Vec/...>` fields (self_value,
func, ints, slice_parts, attrs=Gc<PyDict>, args, cause, context, dunders, gen_id,
repr_text, module_ns, closure_slot, defaults, descr_kind, method_owner) + 2 `RwLock`
(class_ref, type_ref) + plain data (kind, name, fn_id). **No RefCell, no Cell remains on
PyObject.** Every interior-mutability field is machine-enforced by a real lock.
verdict: SOUND
(the stale "18 RefCell fields" in the SAFETY comment is superseded by decision-2; the
locks now present are real, so Send/Sync hold by inspection.)

### ap-obj/src/markers.rs:42 [impl]
claim: (same, Sync)
check: same as :40 — all fields Mutex/RwLock/plain.
verdict: SOUND

### ap-obj/src/markers.rs:44 [impl]
claim: "interior state (state + epoch cells) is only mutated under the no-GIL
worker-serialization protocol (02.09a P4/P5 staged markers)."
check: `PyDict { state: Mutex<DictState>, epoch: AtomicU64 }` (dict.rs:67). The only
mutable fields are a real `Mutex` and an `AtomicU64`; `DictState` is plain data. No
Cell/RefCell. Machine-enforced.
verdict: SOUND

### ap-obj/src/markers.rs:46 [impl]
claim: (same, Sync)
check: same.
verdict: SOUND

### ap-obj/src/markers.rs:48 [impl]
claim: "interior state (state cell) is only mutated under the no-GIL worker-serialization
protocol."
check: `PySet { state: Mutex<SetState> }` (dict.rs:904). Only field is a real Mutex;
`SetState` plain data. Machine-enforced.
verdict: SOUND

### ap-obj/src/markers.rs:50 [impl]
claim: (same, Sync)
check: same.
verdict: SOUND

### ap-obj/src/markers.rs:52 [impl]
claim: "interior state (items + allocated flag) is only mutated under the no-GIL
worker-serialization protocol (02.09a P4/P5 staged markers)."
check: `PyList { items: Mutex<ListStorage>, allocated: Cell<usize> }` (value.rs:439/453).
`items` is machine-enforced (real Mutex). BUT `allocated` is a **non-Sync
`Cell<usize>`**, and it is mutated OUTSIDE the items lock: `reserve_for` (value.rs:704-710)
does `self.allocated.set(new_allocated)` after dropping the `items` guard, and `clear`
(value.rs:832) does `self.allocated.set(0)` after the lock. Two threads calling
`append`/`clear`/`insert_at` concurrently on the same list race on the `Cell<usize>` —
a `Cell` read-modify-write by one thread concurrent with another's `.get()` is a data
race (Cell is not Sync). This is exactly the weak spot the first-pass reviewer flagged.
verdict: NEEDS-PROOF
fix: either (a) move the `allocated` maintenance INSIDE the `items` Mutex and drop the
`Cell` (make `allocated` a plain `usize` field under the lock — capacity is unobservable,
S-01-31), or (b) convert `allocated` to an `AtomicUsize` so the out-of-lock write is a
benign same-value/monotone race. Today the claim "only mutated under worker-serialization"
is FALSE for this field (it mutates on every append/clear), so the marker's justification
rests on the unenforced worker-serialization invariant.

### ap-obj/src/markers.rs:54 [impl]
claim: (same, Sync)
check: same — `allocated` `Cell<usize>` race.
verdict: NEEDS-PROOF
fix: see markers.rs:52 (the Sync marker is the one at risk: a concurrent `allocated`
write while another thread reads it is the UB).

### ap-obj/src/markers.rs:56 [impl]
claim: "interior state (mro Mutex write-once frozen per 02.09a P4, plus
dict/metaclass/class_value) is only mutated under the no-GIL worker-serialization protocol."
check: `TypeObject` (classes.rs:43) fields: `name/qualname/bases/flags` immutable;
`mro: Mutex<Vec<Arc<TypeRef>>>` (write-once after `create`); `dict: Gc<PyDict>`;
`metaclass: RwLock<Option<Arc<TypeRef>>>`; `class_value: RwLock<Option<Value>>`;
`type_version/surgery_version: AtomicU64`. **Every mutable field is a real Mutex/RwLock or
Atomic.** No Cell/RefCell. Machine-enforced; the "worker-serialization" wording in the
SAFETY comment understates it (the locks alone suffice).
verdict: SOUND

### ap-obj/src/markers.rs:58 [impl]
claim: (same, Sync)
check: same as :56.
verdict: SOUND

### ap-obj/src/int.rs:126 [impl]  (NON-SITE)
claim: this is the "CONTRACT" doc block (`// CONTRACT (applies to every \`unsafe impl
Sync\` below...)`). There is NO `unsafe impl` on this line — grep shows `int.rs:126` is
a `//` comment. The real int markers (`Gc<T>=Arc<T>` alias, line 119) carry no
`unsafe impl`; `Arc<T>` is Send/Sync by std when T is.
check: `grep 'unsafe impl' int.rs` → only the comment at 126. `pub type Gc<T> = Arc<T>`
(int.rs:119) needs no marker.
verdict: SOUND (no marker owed; nothing to prove beyond the already-covered payload types)
fix: n/a

### ap-run/src/lxml.rs:119 [impl]
claim: "02.09a P4/P5 staged marker — slot mutation happens only under the DOCS Mutex;
refcount traffic is Arc."
check: `LxDoc { nodes: Vec<LxNode>, root: usize, base_url: Option<String> }`
(lxml.rs:113) is **plain data** — no interior mutability. The `RefCell` is NOT on LxDoc;
it lives in the DOCS table's `Arc<RefCell<LxDoc>>` slots. LxDoc's own `get/get_mut` take
`&self`/`&mut self`. Marking the plain-data arena Send/Sync is sound in itself; the
RefCell concern belongs to the *handles* (SharedDoc/WeakDoc below).
verdict: SOUND
(the marker on LxDoc-the-arena needs no worker-serialization proof; the proof is owed on
the RefCell-wrapped handles instead.)

### ap-run/src/lxml.rs:121 [impl]
claim: "same DOCS-Mutex serialization as the Send marker above."
check: same as :119 — LxDoc is plain data.
verdict: SOUND

### ap-run/src/lxml.rs:157 [impl]
claim: "SharedDoc is an Arc<RefCell<LxDoc>> handle; interior mutation runs under the DOCS
Mutex (02.09a P4/P5 marker chain above)."
check: `SharedDoc(pub Arc<std::cell::RefCell<LxDoc>>)` (lxml.rs:155). The `RefCell`
interior is a real race surface: `.borrow()`/`.borrow_mut()` (lxml.rs:1847/2217/2323/2515…)
mutate `LxDoc.base_url`/`nodes` by index. The DOCS `Mutex` is held for doc *lookup/
upgrade* (lxml.rs:1727), but the `borrow_mut` mutation sites do NOT hold the DOCS lock —
serialization relies on the whole-system rule that only one worker mutates a given doc at
a time. That is the unenforced worker-serialization invariant, not a machine lock.
verdict: NEEDS-PROOF
fix: owed proof — that no two OS threads ever call `.borrow()`/`.borrow_mut()` on the same
`SharedDoc` concurrently (the DOCS table lock is not held across the borrow; only the
worker-protocol serializes). Add a held-DOCS-lock (or per-doc `Mutex`) around every
`doc.borrow_mut()` site, or keep the worker-serialization claim and document it as a
process-wide invariant rather than "DOCS Mutex."

### ap-run/src/lxml.rs:159 [impl]
claim: "same DOCS-Mutex serialization as the Send marker above."
check: same as :157 — `RefCell` interior, borrow sites not under DOCS lock.
verdict: NEEDS-PROOF
fix: see lxml.rs:157.

### ap-run/src/lxml.rs:1570 [impl]
claim: "WeakDoc upgrades to SharedDoc only; every upgrade+mutate sequence runs under the
DOCS Mutex."
check: `WeakDoc(pub std::sync::Weak<std::cell::RefCell<LxDoc>>)` (lxml.rs:1569). Upgrades
to `SharedDoc` (the same RefCell handle above). The Sync marker inherits the
RefCell-interior race of SharedDoc.
verdict: NEEDS-PROOF
fix: see lxml.rs:157 (the proof owed is on the SharedDoc it upgrades to).

### ap-run/src/lxml.rs:1572 [impl]
claim: "same DOCS-Mutex serialization as the Send marker above."
check: same as :1570.
verdict: NEEDS-PROOF
fix: see lxml.rs:157.

### ap-run/src/lxml.rs:1612 [impl]
claim: "witness type (never constructed); its PhantomData carries the
Arc<RefCell<LxDoc>> slots whose mutations are DOCS-Mutex-serialized."
check: `PinsAreTableLocked { _p: PhantomData<Arc<RefCell<LxDoc>>> }` (lxml.rs:1610),
`#[allow(dead_code)]`, never constructed. It exists only to carry the marker so the DOCS
`Mutex<DocRegistry>` (holding `pins: VecDeque<SharedDoc>`) can be `Sync`. The marker is
sound trivially (a never-constructed PhantomData witness), and it delegates the real proof
to the SharedDoc marker.
verdict: SOUND
(it is a witness; no new race surface beyond what SharedDoc already carries.)

### ap-run/src/lxml.rs:1614 [impl]
claim: "same witness/PhantomData argument as the Send marker above."
check: same as :1612.
verdict: SOUND

### ap-run/src/cell_slot.rs:29 [impl]
claim: "the handle is an Arc over a slot whose interior mutation is serialized by the
owning table's lock; the pointer itself is immutable."
check: `CellSlotHandle(pub Arc<std::cell::RefCell<Option<Value>>>)` (cell_slot.rs:17).
The `RefCell` interior holds a closure cell `Option<Value>`. These are shared via `Arc`
across frames (`Frame.my_cells`/`free_cells`, frame.rs:73/75) and across workers
(closure-carrying defs). Borrow sites: `cell.borrow()`/`cell.borrow_mut()`
(frame.rs:289/323/335/361/443). The "owning table's lock" is NOT visibly held at these
borrow sites — serialization is the worker-protocol, not a machine lock. A `RefCell`
shared by two workers doing `.borrow_mut`/`.borrow` concurrently is UB on the borrow flag.
verdict: NEEDS-PROOF
fix: owed proof — that no two workers concurrently borrow the same `CellSlotHandle`
RefCell (closure cell). Either hold a table lock across the borrow or make the slot
`Mutex<Option<Value>>` (machine-enforced) and drop the marker's reliance on the
worker-serialization invariant.

### ap-run/src/cell_slot.rs:31 [impl]
claim: "same table-lock serialization as the Send marker above."
check: same as :29 — the Sync marker is the at-risk one (concurrent `RefCell` borrow).
verdict: NEEDS-PROOF
fix: see cell_slot.rs:29.

### ap-run/src/gcsupport.rs:1863 [impl]  (NON-SITE)
claim: this is a tombstone comment for the RETIRED `GilSendCarrier<T>` blanket carrier
(`// unsafe impl Send/Sync for GilSendCarrier<T>` — "sound only while a process-wide lock
serializes"). There is NO live `unsafe impl` on this line; the carrier is gone (grep
gate holds: `GilSendCarrier` appears only in this comment).
check: `grep -rn 'GilSendCarrier' crates/` → only the comment at gcsupport.rs:1862-1863.
No code.
verdict: SOUND (nothing live to prove; the retired carrier correctly left a tombstone)
fix: n/a

### ap-run/src/frame.rs:729 [impl]
claim: "02.09b worker-only-serialization discipline — fields are Arc handles (refcount
traffic atomic, Decision 1); the FnRegistry is an RwLock (F1); no RefCell/Cell remains on
a cross-thread path."
check: `Interpreter` (frame.rs:561) — the "no Cell remains" claim is **imprecise**: it
holds `frame_stack: Mutex<Vec<Arc<Cell<usize>>>>` (frame.rs:615) and
`active_gen_sink: Mutex<Option<Arc<RefCell<Vec<Value>>>>>` (frame.rs:649). The per-frame
`line_track: Arc<Cell<usize>>` (frame.rs:109) is shared via the `frame_stack` Mutex and is
read by *other* threads (f_back stubs, `frame_stack_pop_pub` at interp.rs:2693). A
`Cell<usize>` written by one worker and read by another is a non-atomic data race. The
Mutex wrapping the Vec does NOT make the contained `Cell<usize>` Sync-safe. The rest of
the struct (registry=Mutex/RwLock, current_exception=Mutex, depth/recursion_limit/
exit_code=Mutex, next_iter_id/next_gen_id=AtomicU64, self_rc=Mutex<Weak>) is
machine-enforced. The owed proof is specifically on the `Arc<Cell<usize>>` /
`Arc<RefCell<...>>` interiors reached through `frame_stack`/`active_gen_sink`.
verdict: NEEDS-PROOF
fix: owed proof — that `frame_stack`'s `Arc<Cell<usize>>` line-track cells and
`active_gen_sink`'s `Arc<RefCell<Vec<Value>>>` are never read/written concurrently by two
workers (only the owning frame's executor writes; readers only observe under the
worker-protocol). Convert `line_track` to `Arc<AtomicUsize>` and `active_gen_sink` to
`Arc<Mutex<Vec<Value>>>` to make the interiors machine-Sync and retire the worker-
serialization dependence.

### ap-run/src/frame.rs:732 [impl]
claim: "same Arc/RwLock interior as the Send marker above; every mutation path holds the
registry or worker lock first."
check: same as :729 — the Sync marker is the at-risk one (concurrent `Cell`/`RefCell`
interiors through `frame_stack`/`active_gen_sink`).
verdict: NEEDS-PROOF
fix: see frame.rs:729.

### ap-run/src/generators.rs:888 [impl]
claim: "the region has a guard page at its low end … exposes >= MIN_STACK_SIZE usable
bytes, base/limit are page-aligned … nothing else aliases the usable span while a
Coroutine owns it. Same contract as corosensei's DefaultStack."
check: `PooledStack { raw: usize, mmap_len: usize, base: StackPointer }`
(generators.rs:751). All fields are immutable `usize`/`StackPointer`; `base()`/`limit()`
are read-only. The `unsafe impl Stack` contract (guard page + min size + alignment +
exclusive ownership) matches corosensei's own `DefaultStack` safety contract; the stack is
pooled per-OS-thread (`STACK_POOL` thread-local) so no cross-thread aliasing. No
interior mutability.
verdict: SOUND

### ap-run/src/generators.rs:912 [impl]
claim: (same, `#[cfg(not(unix))]` arm)
check: non-unix arm delegates to `inner: corosensei::stack::DefaultStack` (the library's
own already-audited implementation). `base/limit/teb_fields/update_teb_fields` forward
to `inner`. No new contract beyond corosensei's.
verdict: SOUND

### ap-run/src/send_value.rs:29 [impl]
claim: "Value is a plain data enum over Arc handles; moving it across threads copies the
16 bytes and bumps/drops atomic refcounts. No thread-local state is reachable through the
move itself. Consumers are required to touch the interior only under the owning table's
mutex."
check: `SendValue(pub Value)` (send_value.rs:24). This is a **Send-only** marker (no Sync
claimed — the doc explicitly says "NOT Sync"). `Value` (value.rs:116) is an enum of
primitives + `Gc<PyX>` (Arc) handles; all payload types have `unsafe impl Send`, so `Value`
is Send. A *move* (not a shared reference) across threads only bumps/drops Arc counts —
no interior is shared. The consumer-must-hold-the-table-mutex contract is the right one.
verdict: SOUND
(Send-only; the Sync risk the contract defers is explicitly NOT claimed here.)

### ap-run/src/send_value.rs:37 [impl]
claim: "same move-safety argument as SendValue above; the payload is touched only by the
thread that dequeues it from the reclaim queue."
check: `SendBox(pub Box<dyn Any>)` (send_value.rs:35). Send-only. `Box<dyn Any>` is Send
iff `dyn Any: Send`; the hand-written marker asserts the boxed payload is Send. The
reclaim-queue protocol (scheduler.rs:695/714) moves the payload to the main thread and the
dequeueing thread is the sole toucher. No Sync claimed.
verdict: SOUND
(mirror: owed only if a `Box` holds a `!Send` type — the contract says the reclaim payload
is always a main-thread-touched Arc tuple, which is Send.)

### ap-run/src/threading.rs:137 [impl]
claim: "ThreadEntry fields are atomics/Arc handles; the raw tid is a plain integer. All
interior state moves through those atomic fields."
check: `ThreadEntry { obj_addr: usize, serial: i64, name: String, daemon: bool,
started: bool, done: Arc<AtomicBool>, ident: Option<i64>, native_id: Option<i64> }`
(threading.rs:119). Every field is either immutable plain data or an `Arc<AtomicBool>`
(`done`). **No RefCell/Cell interior on ThreadEntry itself.** The RefCell is on the
*wrapper* `EntryArc` (below), not on `ThreadEntry`. ThreadEntry's own Send/Sync is sound
by inspection.
verdict: SOUND

### ap-run/src/threading.rs:139 [impl]
claim: "same atomics-only interior as the Send marker above."
check: same as :137 — atomics + immutable plain data only.
verdict: SOUND

### ap-run/src/threading.rs:188 [impl]
claim: "EntryArc is an Arc handle over mutex-protected reclaim state; refcount traffic is
atomic, so a move between threads is sound."
check: `EntryArc(pub Arc<std::cell::RefCell<ThreadEntry>>)` (threading.rs:169). It wraps
`Arc<RefCell<ThreadEntry>>` — the `RefCell` interior is a real race surface. `ThreadEntry`
itself is atomics-only (sound), but the `RefCell`'s borrow-flag is thread-local and
corrupted by two threads calling `.borrow()`/`.borrow_mut()` on the *same* slot
concurrently. In practice the code uses `try_borrow`/`try_borrow_mut` (threading.rs:
321/475/510/710/1054) so a contended borrow *panics-free* (returns Err → retry/skip), but
the borrow-flag data race on a shared RefCell is still UB if two threads touch the same
slot's RefCell in overlapping windows. Serialization is the THREADS-table Mutex + worker
protocol, not a machine lock on the RefCell.
verdict: NEEDS-PROOF
fix: owed proof — that no two threads `.borrow()`/`.borrow_mut()` the same
`EntryArc`'s RefCell concurrently (i.e. every RefCell touch happens under the THREADS
table Mutex, or is the documented try_borrow worker-stamp path which never overlaps the
main-side borrow). The `try_borrow` fallbacks *avoid a panic* but do not make the shared
RefCell machine-Sync; the marker's Sync claim rests on the worker-serialization invariant.
If two paths ever do hold a borrow across a yield, this is the marker that breaks.

### ap-run/src/threading.rs:190 [impl]
claim: "same Arc/mutex interior as the Send marker above."
check: same as :188 — the Sync marker on `Arc<RefCell<ThreadEntry>>` is the at-risk one.
verdict: NEEDS-PROOF
fix: see threading.rs:188.

### ap-run/src/aot_runtime.rs:53 [impl]
claim: "shared with jit_hook's pointer discipline — the manifest lives in the binary's
__DATA segment for the process lifetime; entries are registered once before any module
code runs and read-only afterwards."
check: `AotFnEntry { qualname: String, code_ptr: *const u8, num_slots: u32,
name_table: Vec<String>, ic_ptr: *mut u8, ic_len: u32 }` (aot_runtime.rs:34). All fields
are immutable plain data (raw pointers + String + Vec). No interior mutability. The
`OnceLock<Vec<AotFnEntry>> MANIFEST` is registered once (aot_runtime.rs:51-57) then
read-only; raw pointers into the process-lifetime __DATA segment are never freed.
Send/Sync of a struct of pointers+data is sound.
verdict: SOUND

### ap-run/src/aot_runtime.rs:56 [impl]
claim: "same read-only-after-registration invariant as the Send marker above; concurrent
readers never mutate an AotFnEntry."
check: same as :53 — no interior mutability; `ic_ptr`/`code_ptr` are write-once
process-lifetime pointers.
verdict: SOUND

### ap-codegen-native/src/tierup.rs:149 [impl]
claim: "fast_ptr points into JIT memory that is never freed (free_memory is never called
anywhere; the cranelift-jit default memory provider leaks mapped code on drop by design)
and is immutable after finalize_definitions. Nothing is mutated through it."
check: `FastPathHandle { fast_ptr: *const u8, regions: usize }` (tierup.rs:138). Both
fields are immutable (Copy struct). The Send marker only asserts the raw pointer + usize
can move to another thread — no interior mutability, so it is sound. The never-freed
invariant (module docs lines 20-27: SystemMemoryProvider leaks on drop; nothing calls
`free_memory`) is a *validity* property, not a Send/Sync one; it is documented and
upheld (tierup.rs:679-682 pins the blob on the compiler thread).
verdict: SOUND

### ap-codegen-native/src/tierup.rs:178 [impl]
claim: "same reasoning as FastPathHandle — never-freed JIT memory, immutable after
finalize."
check: `OsrEntryHandle { ptr: *const u8, header: u32 }` (tierup.rs:170). Copy struct of
pointers + int; no interior mutability. Same never-freed pin-until-retire invariant.
verdict: SOUND

### ap-codegen-native/src/tierup.rs:283 [impl]
claim: "the blob is never freed and the pointer is immutable after finalize; the map is
local to the compiler thread (no cross-thread access at all — pointers are handed out by
value)."
check: `PinnedFastPath { ptr: *const u8, _blob: cranelift_jit::JITModule }`
(tierup.rs:269). `Send` marker. `JITModule` owns the mapped-code blob; the `pinned`
HashMap lives only on the compiler thread (tierup.rs:681, moved into `compiler_loop`
via the spawned closure at tierup.rs:403). The Send marker is needed to move a
`PinnedFastPath` (blob + ptr) into the compiler thread's closure; the blob is never
freed (leak-on-drop). No interior mutability, no cross-thread access.
verdict: SOUND

## Summary

Counts (38 real `unsafe impl` lines + 2 comment non-sites, matching the sheet's 39 entries):
- **SOUND: 24** — PyString (Send+Sync), Tuple (Send+Sync), PyObject (Send+Sync),
  PyDict (Send+Sync), PySet (Send+Sync), TypeObject (Send+Sync), LxDoc (Send+Sync),
  PinsAreTableLocked (Send+Sync), PooledStack (2 Stack impls), SendValue, SendBox,
  ThreadEntry (Send+Sync), AotFnEntry (Send+Sync), FastPathHandle, OsrEntryHandle,
  PinnedFastPath, + the 2 non-site comment lines (int.rs:126, gcsupport.rs:1863).
- **NEEDS-PROOF: 12** — PyList (Send+Sync), SharedDoc (Send+Sync), WeakDoc (Send+Sync),
  CellSlotHandle (Send+Sync), Interpreter (Send+Sync), EntryArc (Send+Sync).
- **UNSOUND: 0** — no site has a *concrete demonstrated* concurrent-access path that
  breaks the impl today; every NEEDS-PROOF case is a whole-system worker-serialization
  claim that is asserted but not machine-enforced.

Markers whose justification rests **purely on the unenforced worker-serialization
invariant** (i.e. NOT covered by a machine lock / atomics / immutability):
1. **PyList** (ap-obj/markers.rs:52,54) — `allocated: Cell<usize>` is mutated
   OUTSIDE the `items` Mutex (value.rs:704-710 `reserve_for`, :832 `clear`). This is the
   WEAKEST marker (the reviewer's "weak one"): a concurrent `append`/`clear` from two
   workers races on a non-Sync `Cell<usize>`. Fix: move `allocated` under the `items`
   Mutex or make it an `AtomicUsize`.
2. **EntryArc** (ap-run/threading.rs:188,190) — `Arc<RefCell<ThreadEntry>>`; the
   `RefCell` borrow-flag is a shared, thread-local data race unless every borrow is
   table-Mutex-serialized. The `try_borrow` fallbacks prevent a *panic* but do not make
   the RefCell machine-Sync.
3. **CellSlotHandle** (ap-run/cell_slot.rs:29,31) — `Arc<RefCell<Option<Value>>>`
   closure cells shared across frames/workers; borrow sites (frame.rs:289/323/443) do
   not hold a visible table lock, so Sync rests on the worker protocol.
4. **Interpreter** (ap-run/frame.rs:729,732) — the "no Cell remains" SAFETY comment is
   imprecise: `frame_stack: Mutex<Vec<Arc<Cell<usize>>>` and
   `active_gen_sink: Mutex<Option<Arc<RefCell<...>>>` hold `Cell`/`RefCell` interiors
   reachable from other threads; their concurrency is serialized only by the worker
   protocol, not by the wrapping Mutex.
5. **SharedDoc / WeakDoc** (ap-run/lxml.rs:157,159,1570,1572) — `Arc<RefCell<LxDoc>>`
   handles; the `doc.borrow_mut()` mutation sites are NOT under the DOCS Mutex, so
   interior serialization is the whole-system worker-protocol, not a machine lock.

Note: LxDoc-the-arena, ThreadEntry, PyDict, PySet, PyObject, TypeObject, and all
plain-data / pointer / Atomic / Mutex-locked markers are SOUND by type-system inspection
and do NOT depend on the unenforced invariant.
