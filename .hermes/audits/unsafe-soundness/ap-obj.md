# ap-obj unsafe audit verdicts

Scope: 14 sites from /tmp/unsafe_audit/percrate/ap-obj.txt, plus 2 context-flagged
items (the 14 `unsafe impl Send/Sync` markers in src/markers.rs, and the gc_gate
HOOK fn-ptr item — C9-safety). READ-ONLY audit, 2026-11-27.

## Sheet sites

### crates/ap-obj/src/int.rs:753 [block]
claim: "`limbs` is a valid u32 slice (in-bounds via len()*4); reinterpreted as u8
bytes, the first `n` (<= limb_bytes, proven above) are read and copied — alignment
holds for u8."
check: int.rs:741 `let limbs = magu.to_u32_digits()` — owned `Vec<u32>`, valid for
`limbs.len()*4` bytes (int.rs:742 `limb_bytes = limbs.len() * 4`). int.rs:748
`n = limb_bytes.min(length)` so the read range is within the allocation.
int.rs:716-727 prove `mag_bytes <= length` before the copy (both signed/unsigned
arms return Err on overflow), so the clamp to `n` cannot lose bits.
`from_raw_parts(*const u8, n)` needs only u8 alignment (trivially met) + a valid
`n`-byte range, both hold; `Vec::as_ptr` is non-null even when empty (empty case:
n=0, no reads). Little-endian-only path, gated by `cfg!(target_endian = "little")`
(int.rs:749); BE targets take the safe per-limb loop (int.rs:755-761).
verdict: SOUND
fix: —

### crates/ap-obj/src/wtf8.rs:57 [block]
claim: "buf[..n] is byte-well-formed UTF-8 by construction (the WTF-8 surrogate
form included); str's invariant is byte-well-formedness, and has_surrogates gates
every chars()-based consumer."
check: wtf8.rs:35-53 boundary math verified against the UTF-8 grammar:
cp<0x80 → 1 byte `cp` (leading bits 0xxxxxxx, exact). 0x80..0x800 → `0xC0|(cp>>6)`
= 110xxxxx with cp>>6 in 0..=31 so the 2-byte lead is 0xC2..0xDF (no overlong, no
short/over sequences), continuation `0x80|(cp&0x3F)`. 0x800..0x10000 → 0xE0..0xEF
3-byte form. cp>=0x10000 → `0xF0|(cp>>18)` = 0xF0..0xF7, valid 4-byte lead for
cp <= 0x10FFFF. Empirically confirmed boundary bytes: 0x80→c280, 0x7ff→dfbf,
0x800→e0a080, 0x1000→e18080, 0x3ff→cfbf (all in-range CPython UTF-8). Surrogate
cp 0xD800..0xDFFF → ED A0..BF xx: byte-well-formed (ED is a valid lead,
A0-BF/80-BF valid continuations); Rust's `str` invariant is byte-well-formedness
(checked `from_utf8` would also accept these bytes), so `from_utf8_unchecked`
requires only byte-well-formedness — satisfied for every `cp <= 0x10FFFF`.
Caller discipline verified: `builtin_chr` clamps `cp <= 0x10FFFF` before
`from_code_points` (ap-run/src/builtins.rs:2644-2648); surrogateescape forms
`0xDC00 + byte`/`0xDC00 + x` stay ≤ 0xDFFF (ap-run/src/surr_codec.rs:433,514);
surrogatepair forms `0x10000 + ...` ≤ 0x10FFFF (surr_codec.rs:525-527).
The duplicate in ap-parse::surrogates has identical math.
verdict: SOUND
fix: — (note: the second half of the claim — "has_surrogates gates every
chars()-based consumer" — is a whole-system maintainability invariant, not
something the unsafe block itself needs. Rot risk: a new consumer that
`as_str().chars()` on a surrogate string would silently undercount (chars()
stops at the non-scalar byte sequence); the module doc says byte-level ops stay
on as_str() only where self-synchronization makes them safe. Track that claim as
design invariant, not as part of this block's proof.)

### crates/ap-obj/tests/common/gate_watchdog.rs:83 [block]
claim: "test-only harness — libc flock/proc_bsdinfo/kill calls on fds and pid
values this harness itself created or probed; no lifetime crosses the block."
check: the site is `let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };`
— `std::mem::zeroed` is a SAFE function; the `unsafe` block is vestigial/stylistic
and contains no actual unsafe operation. Zeroing a POD C struct is valid.
verdict: SOUND
fix: — (optional hygiene: drop the redundant `unsafe` wrapper.)

### crates/ap-obj/tests/common/gate_watchdog.rs:87 [block]
claim: same harness boilerplate ("libc flock/proc_bsdinfo/kill calls ...; no
lifetime crosses the block").
check: `libc::proc_pidinfo(pid as c_int, PROC_PIDTBSDINFO, 0, &mut info,
size_of::<proc_bsdinfo>())` (gate_watchdog.rs:88-94). The out-pointer is `&mut
info` (a live local, exactly `size_of` bytes) — matches the libc contract (writes
at most `size` bytes, returns bytes written). The `pid` is probed from a record
this harness itself wrote (gate_watchdog.rs:185-196, `std::process::id()`), or in
the liveness path from `read_holder_record` (a value the harness format-checked
into u32). Result validated at :96-98 (`n != size_of` → `None`), so a short write
never yields a half-initialized read. macOS-only (`#[cfg(target_os = "macos")]`,
:78). No lifetime crosses the block: `info` consumed locally.
verdict: SOUND
fix: —

### crates/ap-obj/tests/common/gate_watchdog.rs:146 [block]
claim: same harness boilerplate.
check: `libc::kill(pid as libc::c_int, 0)` (gate_watchdog.rs:146). Signal 0 is a
no-op liveness/permission probe: no signal delivered, no state mutated; return
0 = process exists, -1/EPERM handled as `Gone` per the documented
foreign-uid fallback (gate_watchdog.rs:140-152, takeover still protected by
LOCK_NB per :245-246). `pid` is a u32 parsed from the harness's own holder
record; `as c_int` is exact for all representable PIDs (32/64-bit macOS
PIDs < 2^31).
verdict: SOUND
fix: —

### crates/ap-obj/tests/common/gate_watchdog.rs:205 [block]
claim: same harness boilerplate.
check: `libc::flock(file.as_fd().as_raw_fd(), LOCK_EX | LOCK_NB)`
(gate_watchdog.rs:205). The fd is the raw fd of the `&std::fs::File` held by the
caller (valid, in-scope through the whole `gate_watchdog_acquire` call);
`as_fd()` borrows only for the expression, `as_raw_fd()` copies the integer —
nothing crosses the block. `LOCK_NB` makes it non-blocking (EWOULDBLOCK → `false`,
:206), so no deadlock hazard from this call itself.
verdict: SOUND
fix: —

### crates/ap-obj/tests/common/mod.rs:135 [block]
claim: "test-only harness — libc flock on an fd this harness opened; the file
guard keeps the fd alive for the call."
check: the actual call is `libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr() as *const c_char, &mut level, &mut size, null_mut(), 0)`
(mod.rs:136-142). The c-literal pointer is `'static`; `level`/`size` are live
locals; the string pointer stays valid for the call. The call is sound. BUT the
SAFETY comment describes a FLOCK on an opened fd — a copy-paste of the
gate_watchdog.rs boilerplate that does not match this call at all. No fd is
touched here.
verdict: SOUND (the call) — comment is a placeholder/copy-paste mismatch.
fix: rewrite the comment to name `sysctlbyname` and its argument lifetimes
(pointer to a 'static name string + live out-locals), not "flock on an fd".

### crates/ap-obj/tests/gate_wait_expiry_smoke.rs:50 [block]
claim: same harness boilerplate ("libc flock/proc_bsdinfo/kill calls on fds and
pid values this harness itself created or probed; no lifetime crosses the block").
check: `libc::flock(holder.as_raw_fd(), LOCK_EX | LOCK_NB)` (smoke:50).
`holder` is the `File` this function opened at :40-46, in scope for the whole
test; fd valid for the call. Non-blocking attempt; on failure the test skips
(:51-54). The later `holder.set_len(0)`/record write (smoke:61-64) is documented
as "call only while holding the flock" (gate_watchdog.rs:182-184) — the flock
is held here until :86.
verdict: SOUND
fix: —

### crates/ap-obj/tests/gate_wait_expiry_smoke.rs:86 [block]
claim: same harness boilerplate.
check: `libc::flock(holder.as_raw_fd(), LOCK_UN)` (smoke:86) releases the lock
the same function acquired at :50; `holder` still in scope (dropped at end of
fn, :87), so the fd is valid. The release is the documented teardown.
verdict: SOUND
fix: —

### crates/ap-obj/tests/gate_watchdog_test.rs:68 [block]
claim: same harness boilerplate.
check: `gate_free()` opens the lock file (test.rs:59-64) then
`libc::flock(file.as_fd().as_raw_fd(), LOCK_EX | LOCK_NB)` (:68). `file` in
scope for the whole fn; fd valid. Non-blocking probe only.
verdict: SOUND
fix: —

### crates/ap-obj/tests/gate_watchdog_test.rs:73 [block]
claim: same harness boilerplate.
check: on probe success, `libc::flock(file.as_fd().as_raw_fd(), LOCK_UN)` (:73)
releases immediately; the gate-free probe never leaves a held lock (that is the
point of `gate_free` — test.rs:57-78). `file` in scope; fd valid.
verdict: SOUND
fix: —

### crates/ap-obj/tests/gate_watchdog_test.rs:107 [block]
claim: same harness boilerplate.
check: child-mode retry loop `libc::flock(file.as_fd().as_raw_fd(), LOCK_EX |
LOCK_NB)` every 100ms under an 8s deadline (test.rs:102-114). On success the
child writes its holder record and exits WITHOUT an explicit `LOCK_UN` —
documented at test.rs:80-84 ("the kernel closes the fd at process exit, which is
exactly the real-world release path the takeover logic must handle"). The lock is
held until the child test-binary process exits; the parent's watchdog takeover
path (gate_watchdog.rs:245-251) is written for exactly this. No lifetime issue:
`file` outlives the loop; the intentional hold-to-exit is the design, not a leak
bug.
verdict: SOUND
fix: —

### crates/ap-obj/tests/gate_watchdog_test.rs:239 [block]
claim: same harness boilerplate.
check: `gate_live_holder_is_never_falsely_stale`: after a `gate_free()` guard
(:223-226, which probes+releases the real gate), the test opens its own holder
file and asserts `libc::flock(holder.as_fd().as_raw_fd(), LOCK_EX | LOCK_NB) == 0`
(:239). `holder` in scope to the end of the fn (:264); fd valid for the call.
On the success path the test records itself and (below, at :263) releases.
verdict: SOUND
fix: —

### crates/ap-obj/tests/gate_watchdog_test.rs:263 [block]
claim: same harness boilerplate.
check: `libc::flock(holder.as_fd().as_raw_fd(), LOCK_UN)` (test.rs:263) releases
the lock acquired at :239; `holder` still in scope (dropped at :264), fd valid.
Symmetric teardown.
verdict: SOUND
fix: —

## Context-flagged items (not in the sheet)

### crates/ap-obj/src/gc_gate.rs:39 [HOOK fn-ptr] (context C9-safety)
claim: the sheet / docs/unsafe-inventory.md row #25 records this as
"`transmute(f)` usize->fn (HOOK)" over an AtomicUsize, with a typed-OnceLock /
AtomicPtr fix documented as the 02.09 gate item.
check: **the open item is already closed in the current tree.** gc_gate.rs:21-29:
the header comment reads "Issue #23 real fix (inventory category c): was
AtomicUsize + usize->fn reinterpretation; OnceLock stores the typed fn directly,
so the call path is fully safe." Line 29: `static HOOK:
std::sync::OnceLock<fn(&Value)>`. `set_hook` (gc_gate.rs:32-34) does
`HOOK.set(f)` (first-wins; the discarded `Err` is documented as intentional —
"First install wins; every in-repo caller installs the same hook for a process
lifetime"). The call path `gc_register_pub` (gc_gate.rs:42-46) does
`if let Some(f) = HOOK.get() { f(v); }` — a typed `fn(&Value)` call, no
transmute, no pointer arithmetic, no usize→fn cast anywhere in the file.
Install discipline verified: the typed `fn(&Value)` signature is the ABI both
installer and caller use; grep across the repo shows every in-repo installer
passes `|v| ap_gc::gc_register(v)` closures (ap-cli/src/bin/ap_mint_eval.rs:38,
ap_gc_eval.rs:48/56/61 — the `nohook` mode deliberately installs a no-op
`|_v| {}` first, which the first-wins rule makes stick — documented at
gc_gate.rs:25-28) and ap-run's `gcsupport::install` / `install_hook_public`
install the same `gc_register_routed` for the process lifetime. No ABI mismatch
is possible (it is a typed fn pointer, not a raw cast). The current line 39 is
`pub fn hook_installed() -> bool { HOOK.get().is_some() }` — no unsafe at all.
`docs/unsafe-inventory.md:80` row #25 still lists the transmute as an open item;
that row is STALE (the burn-down table at docs/unsafe-inventory.md:207 claims the
15 ap-obj sites — "gc_gate.rs hook-fn transmute; 14 `unsafe impl Send/Sync` in
markers.rs" — are fixed, which matches the code).
verdict: SOUND
fix: — (housekeeping only: retire the stale `docs/unsafe-inventory.md:80` row
#25; the code-side C9 item no longer exists. Note the benign
first-install-wins discipline: a test binary that installs a no-op first
silently suppresses a later real-hook install — documented, not UB.)

### crates/ap-obj/src/markers.rs:23-58 [14 × unsafe impl Send/Sync] (context wave-2)
claim: per-type SAFETY comments, e.g. PyString: "interior state is two atomic
idempotent caches ... Sync is proven for this type, not just staged"; staged
types: "interior state ... is only mutated under the no-GIL
worker-serialization protocol (02.09a P4/P5 staged markers)".
check: all 14 impls still present (markers.rs:23,25,31,33,40,42,44,46,48,50,52,54,
56,58). Interior verification:
- PyString (value.rs:213-221): `repr: StrRepr(Box<str> via enum, immutable)` +
  `cached_len: AtomicUsize` + `cached_hash: AtomicI64` → structurally Send+Sync
  (no interior mutability). Marker says "proven, not staged" — justified.
- Tuple (value.rs:382-383): `pub struct Tuple(pub Vec<Value>)`, `#[derive(Debug,
  Clone)]`, no mutation paths after construction (verified: no `self.0` write
  sites; `impl Tuple` at value.rs:396+ is read-only). Immutability demonstrable.
  (Transitively requires the payload markers — see PyList caveat.)
- PyObject (object.rs:73-121): every interior-mutability field is a real
  `Mutex`/`RwLock` (`self_value`, `func`, `ints`, `slice_parts`, `attrs`,
  `args`, `cause`, `context`, `dunders`, `gen_id`, `repr_text`, `module_ns`,
  `closure_slot`, `defaults`, `class_ref: RwLock`, `type_ref: RwLock`,
  `descr_kind`, `method_owner` — 17 lock fields + owned `kind`/`name`/`fn_id`).
  No `Cell`/`RefCell` interior remains. Structurally Send+Sync-sound. NOTE: the
  markers.rs:35-38 staging comment says "PyObject (18 RefCell fields)" — that
  phrasing is STALE (post-02.09b the fields are Mutex/RwLock, per
  object.rs:79-121 and the 02.09b P7 decision-2 notes); the code is sound, the
  comment has rot.
- PyDict (dict.rs:67-85): `state: Mutex<DictState>` + `epoch: AtomicU64` →
  structurally sound (a real mutex guards the algorithmic state; the AtomicU64
  epoch is lock-free single-word).
- PySet (dict.rs:904-907): `state: Mutex<SetState>` → structurally sound.
- TypeObject (classes.rs:43-86): `mro: Mutex<Vec<...>>` (write-once freeze per
  classes.rs:51-58), `dict: Gc<PyDict>`, `metaclass: RwLock`, `class_value:
  RwLock`, `type_version`/`surgery_version: AtomicU64`, owned `String`/`Vec` →
  structurally sound.
- PyList (value.rs:439-454): `items: Mutex<ListStorage>` is fine, but
  `allocated: std::cell::Cell<usize>` is a NON-Sync interior-mutable field that
  the `unsafe impl Sync for PyList` overrides. The Send impl is sound (all
  fields are Send); the Sync impl is justified ONLY by the whole-system
  "no-GIL worker-serialization protocol" — i.e. that at most one worker thread
  mutates any given PyList's `allocated` cell at a time and no cross-thread
  `allocated.set`/write occurs outside that serialized window. That is a
  whole-system invariant (threading.rs post-02.09b soundness record: workers
  share the Arc graph; (c)-class interiors are real mutexes; the collector
  serializes its pass on the process-global COLLECT mutex; worker allocations
  forward through per-worker channels), NOT something verifiable at the
  markers.rs site.
- Global rot risk confirmed (docs/unsafe-inventory.md:243-247 caveat #1 stands):
  the markers' protocol argument and the ap-ce handle-lifetime comments all lean
  on the same whole-system invariant; ap-run/src/threading.rs:15-24 header is
  now STALE — it still says "every OS worker runs the SAME Arc graph behind the
  interpreter lock ... All access is serialized by the GIL, so the RefCell
  borrow discipline holds" (GIL v1 narrative), whereas 02.09b deleted the GIL.
  The narrative the markers cite ("GIL/mutex-serialized by protocol",
  int.rs:126-138 CONTRACT block) partially refers to a lock that no longer
  exists — the post-flip record (threading.rs:70-77) is the current one. If a
  future 02.09-b per-object-lock story changes the serialization window, the
  markers' comments (not the code) are the first thing that goes stale.
verdict: PyString(2), Tuple(2), PyObject(2), PyDict(2), PySet(2), TypeObject(2) =
12 SOUND (interiors are real Mutex/RwLock/Atomic or immutable — structurally
justified now). PyList(2) = NEEDS-PROOF — proof owed: that every write to
`PyList.allocated` (the `Cell<usize>`) and every list-mutation path is executed
only under the worker-serialization window (single owning worker or the
COLLECT-serialized window), with no cross-thread write reachable from a shared
`&PyList`. Until that proof (or the 02.09-b per-object lock) lands, the marker
is a staged claim, exactly as its own comment says.
fix: (1) For PyList, either land the 02.09-b per-object lock on `allocated`
(make it atomic or move it under the `items` Mutex — the capacity invariant
comment at value.rs:442-448 already says items+allocated "move under the SAME
lock"; `allocated` is the one straggler still a raw `Cell`) or document the
explicit proof that no cross-thread `allocated.set` path exists.
(2) Stale-comment rot to clean up while at it: markers.rs:35-38 "18 RefCell
fields" → "17 Mutex/RwLock fields"; threading.rs:15-24 GIL-v1 header → the
post-02.09b record; int.rs:126-138 CONTRACT "GIL v1 serializes" line → post-flip
wording.

## Summary
Sheet sites (14): 14 SOUND, 0 NEEDS-PROOF, 0 UNSOUND.
- int.rs:753, wtf8.rs:57: library unsafe, claims verified against boundary
  math / caller clamps — SOUND.
- 12 test-harness sites (gate_watchdog.rs:83/87/146/205, mod.rs:135,
  gate_wait_expiry_smoke.rs:50/86, gate_watchdog_test.rs:68/73/107/239/263):
  libc flock/kill/proc_pidinfo/sysctlbyname on harness-owned fds and
  harness-written pids; no lifetime crosses any block — all SOUND.

Context-flagged extras (15):
- gc_gate HOOK (C9): SOUND — the documented transmute is already gone; the
  typed `OnceLock<fn(&Value)>` first-wins fix has landed (gc_gate.rs:21-29).
- markers.rs (14 impls): 12 SOUND + 2 NEEDS-PROOF (the PyList pair, on the
  `Cell<usize> allocated` interior, justified only by the whole-system
  worker-serialization protocol).

UNSOUND: none found.

Placeholder / copy-paste / stale-comment list (hygiene, not soundness):
1. One identical SAFETY boilerplate ("test-only harness — libc flock/proc_bsdinfo/
   kill calls on fds and pid values this harness itself created or probed; no
   lifetime crosses the block.") copy-pasted across all 12 test sites (including
   the two `mem::zeroed`/sysctlbyname sites where the text doesn't fit).
2. tests/common/mod.rs:135: comment says "libc flock on an fd" but the call is
   `sysctlbyname` — mismatched copy-paste.
3. gate_watchdog.rs:83: `unsafe { std::mem::zeroed() }` — the `unsafe` block
   around a safe function is vestigial.
4. markers.rs:35-38: "PyObject (18 RefCell fields)" is stale — the fields are
   now 17 `Mutex`/`RwLock` fields post-02.09b.
5. threading.rs:15-24: header still narrates the GIL-v1 story that 02.09b
   deleted — the narrative the markers cite has partially gone stale (rot risk
   confirmed, matches docs/unsafe-inventory.md:243-247 caveat #1).
6. int.rs:126-138 CONTRACT block: "GIL v1 serializes every mutator thread" line
   is stale post-flip (post-flip record is threading.rs:70-77).
7. docs/unsafe-inventory.md:80 row #25 still lists the gc_gate transmute as an
   open item — it is closed in code (row is stale; the burn-down table at
   :207 already counts it fixed).
