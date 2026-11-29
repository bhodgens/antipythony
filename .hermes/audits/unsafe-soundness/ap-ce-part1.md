# ap-ce unsafe audit — part 1 (sites 0-155 of 468)

Read-only audit 2026-11-27. Whole-system invariants cited: (W1) ce dispatch is
single-worker-per-interpreter (02.09 P2 decision), so `RefCell::payload`
re-entrant borrows cannot happen on the ce dispatch path; (W2) minted
`CeObject` handles are `Box::into_raw`'d and never freed (state.rs:142-161) —
reclamation is the tracing GC's job, `ce_xdecref` never frees (state.rs:286-299).

Legend: [block] raw-deref/unsafe block, [ufn] unsafe fn, [transmute],
[externC-decl] `unsafe extern "C"` entry, [externC] extern "C" linkage.

## crates/ap-ce/src/api.rs

### api.rs:63 [ufn]
claim: "p is caller-supplied per the CPython ABI: NULL (handled below) or a valid
NUL-terminated C string whose storage outlives the returned borrow (...; AUDIT: verify)"
check: `cstr` (api.rs:63-68) null-checks then `CStr::from_ptr(p).to_bytes()`; every
caller in this file immediately does `.to_string()` / `.into_owned()` (api.rs:83,
api.rs:119-121), so no `&'a str` outlives the call. The borrow is therefore valid
even for non-static storage; only the NUL-termination precondition depends on the
caller. All callers pass `(*fields)[0]` (a PyModuleDef m_name, include/apx_python.h:38)
or `(*md).ml_name` (apx_python.h:30) from extension tables that are static /
module-init-lifetime per the header contract; extensions compiled against the header
honor it. The AUDIT marker in the comment itself flags the residual.
verdict: NEEDS-PROOF — the `&'a str` lifetime is demonstrated local at all call
sites (sound in practice); what remains unproven is the NUL-termination/validity of
extension-supplied `m_name`/`ml_name` from C, which rests on the apx_python.h
contract, not on code in this repo.
fix: keep the `.to_string()`-at-call-site discipline and note that any future
use of the returned `&str` beyond the call turns this into a dangling-borrow bug.

### api.rs:77 [ufn]
claim: doc (api.rs:74-76): "`def_base` points at the C `PyModuleDef` whose first
field is `m_name` (char*); the layout contract lives in the header shim."
check: the pun at api.rs:80-82 (`def_base as *const [*const c_char; 4]`) requires
repr(C) `PyModuleDef { m_name, m_doc, m_size, m_methods }` to begin with two
`*const c_char` words. Confirmed against the C header: include/apx_python.h:37-42
(`const char *m_name; const char *m_doc; Py_ssize_t m_size; PyMethodDef *m_methods;`)
and the CPython differential arm tests/ce-s1/apx_cpython_compat.h:26-30
(`apx_ModuleDef4`, m_size is `long`/Py_ssize_t) — both arms have the identical first
4 fields, so the cast reads the same 32 bytes either runtime. `cstr(name_ptr)` and
the m_methods walk (api.rs:116-130) are sound on that layout; the walk trusts the
extension's NULL-terminated table (header contract, apx_shim.c:253 mirrors it).
`module_create` is reached via PyModule_Create2 (exports.rs:406) from
apx_module_create_impl-shaped C (compat header :84), where `def` is a live
PyModuleDef.
verdict: SOUND — layout demonstrated against both C headers (apx_python.h + compat
arm), no free side; the residual (extension must not pass a non-4-field struct)
is the header contract and matches the differential arm.

### api.rs:136 [ufn]
claim: doc (api.rs:134-135): "the header shim walks the C method table and calls
this per entry" — no explicit SAFETY comment on the fn itself.
check: `module_add_function(module, ...)` derefs `&*module` at api.rs:139 with a
payload borrow held while `ns.set` runs (api.rs:150). Two call sites:
(a) `module_create` api.rs:126 with `h` minted 16 lines earlier in the same fn —
minted handle, borrow is not held across the `method_registry()` lock (the
`mod_name` block ends at api.rs:161 before the push), sound;
(b) not exported directly — the equivalent path goes through
`apx_method_register` (exports.rs:638), audited separately. Worker-serialization
(W1) covers re-entrancy on the C-dispatch path.
verdict: SOUND — owned-function path uses a freshly minted handle; borrow is
short and not held across another borrow of the same RefCell.

### api.rs:188 [block]
claim: "rec.handle was minted by module_create (a Box::into_raw'd CeObject that
the ce layer never frees), so the deref is valid; the payload borrow is short with
no re-entrant borrow on this path."
check: `rec.handle` is pushed as `h as usize` by module_create (api.rs:105) and
nothing in ap-ce frees handles (W2: state.rs:286-299 `ce_xdecref` = pure refcnt
decrement; no `Box::from_raw` anywhere in ap-ce — verified by grep of the crate:
the only `into_raw` sites are state.rs:148,160). The deref+read-borrow at api.rs:189
releases before the fn returns; `module_ns` is called by ap-run's import seam,
not on a ce dispatch path that holds the borrow, so no re-entrant borrow even
without W1.
verdict: SOUND — mint-registry invariant demonstrably holds (registry entries are
created only from live mints; handles never freed).

### api.rs:223 [block]
claim: "tp_init came from the extension's PyType_Slot table compiled against OUR
apx headers; on S0 the InitRaw (self, args, kwds) signature collapses to the
PyCFunctionRaw (self, args) shape, preserving the ABI."
check: InitRaw is `fn(self,args,kwds)->c_int` (ffi_types.rs:17-18); PyCFunctionRaw
is `fn(self,args)->PyObjPtr` (ffi_types.rs:9). Both are 3-arg / 2-arg
`unsafe extern "C"` fn pointers with identical bit layout (one pointer word, same
target ABI) on every supported target, so the transmute itself is a valid
pointer pun. But the CPython slot shape for tp_init is
`int (*)(PyObject*, PyObject*, PyObject*)` while the stored
`SpecRecord::tp_init: Option<SlotFn>` is called by ce_bridge.rs:269 as
`f(self, args)` with 2 args and the 3rd arg (kwds, passed as NULL per
type_from_spec_normalized's comment api.rs:213-216) is dropped by the caller —
the callee is an external C fn, so reading an extra arg register is ABI-harmless
on SysV/APPCALL, and the return word is reinterpreted int->pointer (ce_bridge.rs:274
`r as isize`) which is documented. The claimed invariant ("preserves the ABI")
is therefore true at the pointer level; the kwds-collapse semantics (kwds always
NULL) are guaranteed only because ap-run's ce_bridge is the sole caller.
verdict: NEEDS-PROOF — pointer transmute is sound (layout equivalence of fn
pointers); the owed proof is that no other caller can invoke the stored
`SlotFn` with a genuine 3-arg expectation. Verified by grep: the only tp_init
invocations are ce_bridge.rs:237-239 + 269 (single caller) and `call_slot`
(api.rs:260), which also passes 2 args. No failing scenario found; claim rests
on that single-caller property, which is asserted not encoded.
fix: none required for soundness; optionally assert/document the single-caller
property at the SlotFn definition.

### api.rs:223 [transmute]
claim: same as the enclosing block (see api.rs:223 [block]).
check: see above — 2-arg vs 3-arg fn-pointer layouts are bit-identical on the
supported ABIs; the transmute produces a valid fn pointer whose call shape
(2 args + NULL kwds) is what the C side was written to honor (api.rs:213-216).
verdict: NEEDS-PROOF (same proof owed as the block site: single-caller kwds-drop).

### api.rs:238 [block]
claim: "GetterRaw (self, closure) collapses to the PyCFunctionRaw (self, args)
shape on S0 per type_from_spec_normalized; the pointer came from the extension's
PyType_Slot table compiled against our headers."
check: GetterRaw is `fn(self, closure)->PyObjPtr` (ffi_types.rs:12) — same arg
count and return shape as PyCFunctionRaw, only the 2nd parameter's C meaning
differs (closure vs args-tuple). ce_bridge.rs:243-248 calls getters through
`snap.getter_at(gi)` → SlotFn → 2-arg call, passing the args tuple as the
"closure" slot; the C getter was compiled against apx_python.h:68 where the 2nd
param IS `void *closure` — the extension's own getset code (if any in the
probes) treats it as an opaque closure. Pointer layouts identical (fn pointers
are size/align-equivalent), transmute is a pure pointer reinterpretation.
verdict: SOUND — bit-layout equivalence of fn pointers is demonstrable and the
meaning-of-arg-2 collapse is the documented S0 contract (the C side was written
against the header, so what it sees is exactly what we pass).

### api.rs:238 [transmute]
claim: same as the enclosing block.
check: fn-pointer layout equivalence (GetterRaw ↔ PyCFunctionRaw: identical
arg count 2, identical return, identical `extern "C"` ABI) — no bit-width,
alignment or padding difference on any supported target.
verdict: SOUND.

### api.rs:244 [block]
claim: "SetterRaw (self, value, closure) collapses to the PyCFunctionRaw
(self, args) shape on S0 per type_from_spec_normalized; the pointer came from
the extension's PyType_Slot table compiled against our headers."
check: SetterRaw is `fn(self, value, closure)->c_int` (ffi_types.rs:13-14) —
3 args, int return; PyCFunctionRaw is 2 args, pointer return. As fn pointers
the layouts still coincide (one word each), so the transmute is a valid pun.
BUT: grep of ap-run shows NO setter dispatch — `setter_at` (slots.rs:289-292)
has zero callers in ap-run, ce_bridge has no 's' entry arm, and
`type_from_spec_normalized` hands `s` into `from_spec` which stores it but the
marker table only installs `__new__`/`__init__`/`m#i`/`g#i` markers
(slots.rs:148-195) — setter slots are registered but never invoked. The claim
"collapses to the PyCFunctionRaw shape" is false in substance: a setter
returning `int` is not a `PyObject*` fn, and if any future caller used the
transmuted pointer with the PyCFunctionRaw semantics the return word would be
misread (int 0 == NULL handle).
verdict: NEEDS-PROOF — today inert (no call path, verified: setter_at unused),
but the comment's claim is wrong: this is NOT a shape-preserving collapse.
Proof owed: that no dispatch path exists or will exist calling the stored
setter through the PyCFunctionRaw shape; a future setter-wiring commit must
use the 3-arg InitRaw-like treatment (int return, 3 args), like ce_bridge's
tp_init arm.
fix: mark the setter transmute with its real contract (3-arg int-return pun,
never callable as PyCFunctionRaw) so a future dispatcher wires it correctly.

### api.rs:244 [transmute]
claim: same as the enclosing block.
check: see api.rs:244 [block] — pun is layout-legal; semantics are a 3-arg int
return misrepresented as a 2-arg pointer fn; currently no caller.
verdict: NEEDS-PROOF (inert today; claim text is inaccurate).

### api.rs:260 [ufn]
claim: doc (api.rs:258-259): "Call a registered slot fn: (self_or_cls, args
tuple handle) -> handle. NULL return + err_is_set => Python exception in
flight." No SAFETY comment on the fn.
check: `call_slot` invokes `(f.0)(slf, args)` where f is a SlotFn from the
spec registry (api.rs:265); callers: ce_bridge.rs:269 (with the SAFETY comment
at ce_bridge.rs:265-268 covering the same invariants) — grep shows no other
callers of `ap_ce::api::call_slot`. The fn pointer's validity is the
extension's (slot tables are static C data in the loaded extension .so/.dylib,
valid for process lifetime); slf/args are live minted handles by construction
at the call site.
verdict: SOUND — external C fn pointer from the extension's own static tables;
single caller (ce_bridge) documents the invariants; no re-entrancy hazard
(single-threaded mutator, W1).

### api.rs:318 [block]
claim: "rec.handle was minted by module_create (Box::into_raw'd and never
freed), so the deref is valid; borrow_mut has no concurrent or re-entrant
borrow on this path (worker-serialization protocol)."
check: `module_install_class` (api.rs:308-326) is called from
`from_spec` (slots.rs:202-204) during type registration (import time), which
is NOT a ce-dispatch path — no RefCell borrow is held by any C slot on that
stack, so the borrow_mut at api.rs:319 cannot re-enter even without W1.
Handle lifetime: registry entries are mints, never freed (W2). The
module_registry Mutex guard is held across the unsafe block (api.rs:309) —
`ns.set` cannot call back into module_registry, so no lock re-entrancy.
verdict: SOUND — minted-registry deref demonstrably valid; the stronger
(non-W1) argument holds because registration happens at import time, outside
the C-dispatch stack.

## crates/ap-ce/src/exports.rs

### exports.rs:1 [externC-decl]
claim: module doc (exports.rs:1-5): "The exported S0 C-API symbols
(`#[no_mangle] extern "C"`) — the surface extensions link against." — no
SAFETY comment at line 1.
check: line 1 is a doc line; the file-level contract is the header-shim
surface. No unsafety at the site.
verdict: SOUND — nothing to verify; the symbol declarations below are each
audited at their own sites.

### exports.rs:21 [externC-decl]
claim: doc "Py_INCREF" (exports.rs:19). No SAFETY comment.
check: `Py_IncRef` is a SAFE `extern "C"` fn (no `unsafe` keyword) wrapping
`ce_newref` (state.rs:269-271 → bump_refcnt state.rs:275-283, whose deref is
the actual unsafe site, documented there). Null-guarded (exports.rs:22).
The unsafe deref's contract (minted handle, never freed) is at state.rs:276-277.
verdict: SOUND — the site itself is a safe fn; its unsafety lives in
bump_refcnt which is covered by the W2 minted-handle invariant.

### exports.rs:29 [externC-decl]
claim: doc "Py_DECREF" (exports.rs:27). No SAFETY comment.
check: safe fn wrapping `ce_xdecref` (state.rs:286-288 → drop_refcnt
state.rs:291-299: pure refcnt decrement, NEVER frees — state.rs:295 `if *r !=
isize::MAX && *r > 0`). Null-guarded. The "never drives reclamation"
invariant (state.rs:114) means an underflow/overflow of the emulated count
cannot free a live object; tracing GC owns memory.
verdict: SOUND.

### exports.rs:37 [externC-decl]
claim: doc "Py_REFCNT (debug/diagnostic surface)" (exports.rs:35). No SAFETY
comment on the fn; the block has one (see :44).
check: null-guarded at exports.rs:38; non-null path delegates to the :44 block.
verdict: SOUND (site is the guard; the deref is audited at :44).

### exports.rs:44 [block]
claim: "o is non-null (checked above) and is a Box::into_raw'd CeObject the ce
layer never frees; this is a plain isize read of the emulated refcount field."
check: null-check at exports.rs:38-40 precedes the read; W2 holds (no
from_raw/free in ap-ce). Non-null C-supplied pointers: `Py_Refcnt` is the
header's `long Py_Refcnt(PyObject *)` (apx_python.h:90) — a diagnostic helper;
the CPython differential arm maps it to Py_REFCNT (apx_cpython_compat.h:93) so
extension sources passing arbitrary live PyObject* are the intended use. A
bogus non-minted non-null pointer would be a caller contract violation (same
class as passing a stack variable to Py_DECREF on CPython) — no documented use
case does that.
verdict: SOUND — non-null C handles in this API surface are minted ce handles
or the immortal singletons (state.rs:130-140), all live process-lifetime.

### exports.rs:55 [externC-decl]
claim: header-shim comment (exports.rs:49-52): Py_None as function per the
`#define Py_None (apx_Py_None())` contract.
check: returns `py_none()` (state.rs:130-132) — the OnceLock-minted immortal
singleton; no unsafety at the site.
verdict: SOUND.

### exports.rs:60 [externC-decl]
claim: same family (exports.rs:49-52).
check: `py_true()` immortal singleton (state.rs:134-136).
verdict: SOUND.

### exports.rs:65 [externC-decl]
claim: same family.
check: `py_false()` (state.rs:138-140).
verdict: SOUND.

### exports.rs:74 [externC-decl]
claim: none (site is a bare `pub unsafe extern "C" fn` decl).
check: `PyLong_FromLong` constructs a new handle via `new_handle` (safe,
Box::into_raw) — `Int::from_i64(v as i64)` truncates a c_long to i64; on
LP64 c_long is i64 so exact; on ILP32 (32-bit) c_long is i32, `v as i64` is a
zero/sign extension of the value C actually passed — correct. The `unsafe`
on the decl carries no precondition beyond "may be called from C".
verdict: SOUND.

### exports.rs:82 [externC-decl]
claim: none.
check: `Int::from_i64(v)` exact i64 pass-through.
verdict: SOUND.

### exports.rs:87 [externC-decl]
claim: none.
check: `v as i64` from c_ulong: LP64 exact; ILP32 sign-extends a 32-bit value —
the C value passed is what the caller holds, so faithful.
verdict: SOUND.

### exports.rs:95 [externC-decl]
claim: none at the decl; the body's unsafe call has one (see :103).
check: `as_i64(h)` (value_conv.rs:120-137) null-checks internally
(value_conv.rs:21-23) and derefs a minted handle — a NULL `o` from C is
handled, not UB.
verdict: SOUND.

### exports.rs:103 [block]
claim: "h is non-null here (as_i64 returned None only for a non-int payload);
type_name_of null-checks and derefs a live, never-freed handle, so the call
is sound."
check: the claim is partly wrong: `as_i64` returns None for a NULL handle too
(value_conv.rs:21-23 `if h.is_null() { return None; }`), so the "non-null
here" inference does NOT hold when `o` is NULL. But `type_name_of`
(export.rs:467-481) null-checks first (`if h.is_null() { return "<null>" }`),
so the deref never happens on NULL. The non-NULL path: minted handle, W2.
No UB either way.
verdict: SOUND — the comment's reasoning is flawed (NULL reaches this branch)
but the code is safe via type_name_of's own null check.
fix: correct the comment (the branch is reachable with NULL h; safety comes
from type_name_of, not from as_i64's None meaning).

### exports.rs:114 [externC-decl]
claim: none at the decl (body same as :95, comment at :122).
check: same as :95/:103.
verdict: SOUND.

### exports.rs:122 [block]
claim: same as :103.
check: identical analysis — NULL reachable, type_name_of null-guards.
verdict: SOUND (comment same flaw as :103).

### exports.rs:133 [externC-decl]
claim: none.
check: `new_handle(CeKind::Float, ...)` safe construction.
verdict: SOUND.

### exports.rs:138 [externC-decl]
claim: none at the decl; body has one (see :143).
check: site is the decl; `o` may be NULL from C — handled at :143 via the
claim + the `_` arm of the match calling type_name_of (null-guarded).
verdict: SOUND.

### exports.rs:143 [block]
claim: "caller precondition — h is a live minted ce handle (the C callers
null-check per the apx header contract; handles are Box::into_raw'd and never
freed), so the deref is valid; the payload borrow is short."
check: the claim is FALSE as written for this entry: `PyFloat_AsDouble` does
NOT null-check `o` before deref — `(&*h).payload.borrow()` at exports.rs:144
derefs h unconditionally. A C caller passing NULL (the documented CPython
behavior of passing NULL when an error is in flight, e.g. after a failed
PyArg_ParseTuple in some shim dialects) would be UB. The header (apx_python.h)
documents PyFloat_AsDouble as a plain `PyObject*` param with no "live
handle" guarantee; CPython itself returns NaN and raises on NULL with
TypeError. Every other entry in this file null-checks; this one does not.
verdict: UNSOUND — failing scenario: C extension calls
`PyFloat_AsDouble(NULL)` (legal under the CPython API surface; e.g. an error
path where the object slot is NULL) → `&*h` on a null pointer → UB.
fix: null-check `o` up top (return NaN + err_set("TypeError","must be real
number, not 'NoneType'") like CPython's NULL handling).

### exports.rs:164 [externC-decl]
claim: none.
check: branch on `v != 0` returning the immortal true/false singletons.
verdict: SOUND.

### exports.rs:173 [externC-decl]
claim: none (doc family: "Constructors").
check: null-checks `s` (exports.rs:174-177), then `CStr::from_ptr` — NUL
termination is the CPython contract for PyUnicode_FromString (CPython also
undefined-behaviors on non-NUL-terminated input, so the precondition is
faithful, not a divergence).
verdict: SOUND.

### exports.rs:183 [externC-decl]
claim: none.
check: null-checks `s` (exports.rs:184-187); then `from_raw_parts(s as *const
u8, n as usize)` (exports.rs:188) — if `n` is negative the cast `n as usize`
wraps to a huge value → out-of-bounds slice → UB. CPython's
PyUnicode_FromStringAndSize with negative n returns NULL + error (or
Py_SIZE_INVALID check); the documented S0 surface does not guard this.
verdict: UNSOUND — failing scenario: C caller passes a negative `n`
(legal CPythonesque misuse, e.g. a bug or fuzz input) → `n as usize` wraps →
`from_raw_parts` with a giant len → UB (heap read).
fix: guard `n < 0` → err_set + return NULL (or clamp), mirroring CPython's
Py_SIZE_INVALID handling.

### exports.rs:197 [externC-decl]
claim: doc (exports.rs:193-195): "hands out a pointer INTO the handle's string
(stable: the payload String lives as long as the process — we never free)".
check: NULL input is NOT checked here (the fn body starts at exports.rs:197;
`let h = o as CeHandle;` then the :205 block derefs). See :205.
verdict: NEEDS-PROOF (site delegates to :205).

### exports.rs:205 [block]
claim: "caller precondition — h is a live minted ce handle (the C callers
null-check per the apx header contract; handles are Box::into_raw'd and never
freed), so the deref is valid; the payload borrow is short."
check: same failure as :143 — `(&*h).payload.borrow()` at exports.rs:206
derefs without a null check on `o`. `PyUnicode_AsUTF8AndSize` in CPython
returns NULL + TypeError on a non-str/NULL object, not UB; the "C callers
null-check" claim is unenforceable for an exported symbol callable by ANY
linked extension. The NUL-terminated leaked copy (exports.rs:219-222) is
documented and consistent (process-lifetime leak, bounded by call count).
verdict: UNSOUND — failing scenario: `PyUnicode_AsUTF8AndSize(NULL, &sz)`
(NULL object in an error state) → null deref → UB.
fix: `if o.is_null() { err_set("TypeError", ...); return null() }` before the
deref, matching CPython's NULL behavior.

### exports.rs:238 [externC-decl]
claim: doc "PyObject_Str fallback for the S0 dispatch surface."
check: `to_value(h)` (value_conv.rs:14-23) null-checks internally; no deref
at this site beyond the safe call.
verdict: SOUND.

### exports.rs:257 [externC-decl]
claim: doc "PyObject_Repr."
check: same — `to_value` null-guards internally; `repr` on the value is safe.
verdict: SOUND.

### exports.rs:275 [externC-decl]
claim: none.
check: `Vec::with_capacity(n.max(0) as usize)` — negative n clamps to 0;
allocation is safe (0 or a bounded size).
verdict: SOUND.

### exports.rs:283 [externC-decl]
claim: none at decl; body has one (see :288).
check: site is the decl; the deref is at :288.
verdict: NEEDS-PROOF (delegates to :288).

### exports.rs:288 [block]
claim: "caller precondition — h is a live minted ce handle (the C callers
null-check per the apx header contract; handles are Box::into_raw'd and never
freed), so the deref is valid; the payload borrow is short."
check: `(&*h).payload.borrow()` at exports.rs:289 with NO null check on `o`.
CPython's PyTuple_Size(NULL) is not legal (documented "o must be a tuple"),
but a NULL-passing caller is a contract violation, not documented use —
UNLIKE :143/:205 there is no documented CPython scenario that passes NULL
legally here. Every S0 caller in the probes (tests/ce-s1/containers.c etc.)
passes a minted handle. The claim is a caller precondition, not verifiable
from this file alone, but the W1/mint invariant + probe discipline support
it. (Consistent with :143/:205 I still flag the missing guard; for Size the
CPython contract explicitly forbids NULL, so no documented failing scenario.)
verdict: NEEDS-PROOF — proof owed: no exported caller path passes NULL (the
probes don't; CPython's own contract for PyTuple_Size says "o must be a tuple
object", so NULL is a caller bug on both runtimes — unobservable divergence).

### exports.rs:302 [externC-decl]
claim: doc "PyTuple_SetItem: STEALS a reference on success (CPython contract)."
check: site is the decl; body at :307.
verdict: NEEDS-PROOF (delegates to :307).

### exports.rs:307 [block]
claim: "caller precondition — h is a live minted ce handle (...), so the
deref is valid; the payload borrow is short."
check: two borrows on `h.payload` in one fn: a read borrow at
exports.rs:308 (`matches!(&(*h).payload.borrow().as_ref(), ...)`) released
before the borrow_mut at exports.rs:314 — sequential, not nested: sound.
NULL `o`/`v`: CPython contract "o must be a tuple, i valid index, v may be
NULL" — v=NULL is legal and the code stores `null as CeHandle` into the Vec,
which later mints/derefs (PyTuple_GetItem on that slot would deref NULL →
UB). CPython itself stores NULL in the tuple slot on success (the tuple
becomes corrupted but that's the documented steal-contract). For `o`
NULL: same class as :288 — CPython contract forbids it. The v=NULL
consequence (later NULL-deref in GetItem/Size-of-item) is a documented
CPython-compatible behavior, not a new UB divergence.
verdict: NEEDS-PROOF — proof owed: no documented use case stores a
non-NULL-able handle; the v=NULL case mirrors CPython exactly (both runtimes
corrupt the same logical slot).

### exports.rs:326 [externC-decl]
claim: none at decl (doc: "PyTuple_GetItem").
check: body at :331.
verdict: NEEDS-PROOF (delegates to :331).

### exports.rs:331 [block]
claim: "caller precondition — h is a live minted ce handle (...), so the
deref is valid; the payload borrow is short."
check: `(&*h).payload.borrow()` at exports.rs:332, no null check; CPython
contract: "o must be a tuple" (NULL illegal). Negative i: exports.rs:333
guards `i >= 0` (divergence from CPython which also rejects negatives —
recorded in the containers.rs note, exports_containers.rs:1208-1209).
verdict: NEEDS-PROOF — NULL handling unguarded (same class as :288;
CPython contract forbids NULL so no documented failing scenario).

### exports.rs:345 [externC-decl]
claim: none.
check: `vec![py_none(); n.max(0) as usize]` — CPython PyList_New(negative)
returns NULL + error; here it makes an empty list (divergence, documented
in S0 style; not UB). NULL singleton handles in the vec are fine.
verdict: SOUND (behavioral divergence, not unsafety).

### exports.rs:353 [externC-decl]
claim: none at decl; body at :358.
check: site is the decl.
verdict: NEEDS-PROOF (delegates to :358).

### exports.rs:358 [block]
claim: "caller precondition — h is a live minted ce handle (...), so the
deref is valid; the payload borrow is short."
check: borrow_mut at exports.rs:359, no null check on `o`; CPython contract:
"list" receiver required. `v` may be NULL (CPython Appends NULL = None?
no — CPython PyList_Append(list, NULL) adds a real NULL slot? Actually
CPython's PyList_Append increments item and stores it; passing NULL stores
NULL, same corruption class as SetItem above) — mirrored, not divergent.
verdict: NEEDS-PROOF — NULL `o` unguarded (CPython contract forbids it);
v=NULL case is CPython-faithful.

### exports.rs:371 [externC-decl]
claim: none.
check: `new_handle(CeKind::Dict, PyDict::new())` — safe.
verdict: SOUND.

### exports.rs:376 [externC-decl]
claim: none at decl; body has one (see :386).
check: site is the decl.
verdict: NEEDS-PROOF (delegates to :386).

### exports.rs:386 [block]
claim: "k was null-checked and is NUL-terminated (PyDict_SetItemString
contract), so from_ptr is in-bounds; h is a live minted handle, the deref
valid, the borrow_mut short (worker-serialization protocol)."
check: k null-checked (exports.rs:377-380); NUL-termination is the
PyDict_SetItemString contract (faithful to CPython). h NOT null-checked —
CPython contract: mp must be a dict (NULL illegal). `to_value(v as CeHandle)`
at exports.rs:390 null-guards v internally. borrow_mut at :387 short,
W1-covered.
verdict: NEEDS-PROOF — NULL mp unguarded (CPython contract forbids it; no
documented failing scenario).

### exports.rs:406 [externC-decl]
claim: none (doc: "Module API" header + fn doc at api.rs:74-76 for
module_create).
check: delegates to `api::module_create` (audited at api.rs:77).
verdict: SOUND (inherits api.rs:77 verdict).

### exports.rs:412 [externC-decl]
claim: doc "PyModule_AddObject (steals on success)."
check: body at :427.
verdict: NEEDS-PROOF (delegates to :427).

### exports.rs:427 [block]
claim: "name was null-checked above; m is a live minted module handle (the ce
layer never frees handles), so the deref is valid and the borrow is short
(worker-serialization protocol)."
check: name null-checked (exports.rs:417-419). m NOT null-checked before the
deref at exports.rs:428 — a C caller passing a NULL module (error path) →
null deref UB. CPython's PyModule_AddObject(NULL,...) crashes CPython too
(NULL-deref), so this is a faithful crash parity, NOT a divergence — but the
claim "m is a live minted module handle" is unenforceable for a NULL input
and the code has no guard.
verdict: NEEDS-PROOF — crash parity with CPython documented (CPython
PyModule_AddObject also NULL-derefs m); no guard, no documented C scenario
passes NULL (it's a caller bug on both runtimes).

### exports.rs:447 [externC-decl]
claim: doc "PyType_Ready: a no-op on S0."
check: returns 0 unconditionally; `_t` unused.
verdict: SOUND.

### exports.rs:453 [externC-decl]
claim: doc "PyObject_TypeCheck-ish helper the header shim uses for Py_TYPE."
check: body at :461.
verdict: NEEDS-PROOF (delegates to :461).

### exports.rs:461 [block]
claim: "h is non-null (checked above); type_name_of only reads the handle
payload and type_name_cstr returns a static literal pointer."
check: null check at exports.rs:454-457 precedes the deref; type_name_of
(export.rs:467-481) null-guards again; `type_name_cstr` (exports.rs:483-487)
returns `b"object\0"` — the function name is a misnomer: it ignores its arg
and always returns "object" (the per-kind table the comment promises is NOT
implemented — every non-null handle reads as "object"). No UB; a
behavioral gap (heap type names don't surface through apx_TypeName).
verdict: SOUND (no unsoundness at the site) — but record: type_name_cstr
is a stub; the "per-kind static table" in the comment is not implemented.

### exports.rs:467 [ufn]
claim: "callers pass h as a live minted ce handle (Box::into_raw'd, never
freed) or null (handled below); the payload RefCell borrow is short
(worker-serialization protocol, the markers.rs claim)."
check: null-check at exports.rs:468-470; deref at :471 on the non-null
path; payload borrow released at end of `match` before the fn returns;
`record_clone` (slots.rs:258-270) locks a separate Mutex, not the RefCell.
W1 covers re-entrancy on the dispatch path. All callers in this file
(export.rs:292,310,325,394,511) pass either a minted handle or the C-supplied
pointer (the PyErr_SetString `exc` at :511 is C-supplied — see :508).
verdict: SOUND.

### exports.rs:494 [externC-decl]
claim: doc "S0: exc is accepted for API shape..." (exports.rs:494-497).
check: site is the decl; body at :508.
verdict: NEEDS-PROOF (delegates to :508).

### exports.rs:508 [block]
claim: "exc is null-checked inside this block; a non-null exc is a live minted
handle (usually the apx_PyExc_<Name> Str token), so the deref inside the block
is valid and the payload borrow is short."
check: the null check is INSIDE the block (exports.rs:509-510), so the
non-null arm at :511 derefs a C-supplied pointer that is only claimed to be
a minted handle. The PyExc_* tokens in this API surface ARE minted Str
handles (apx_exc! macro, exports.rs:538-557), and the shim passes exactly
those (apx_shim.c:27,124); the Opaque class Values (leaf 1005c) are minted
handles too (state.rs:207,220). So on every documented path exc is a mint.
A malformed C caller passing an arbitrary non-minted pointer would be UB —
same class as the :143 findings but here the tokens are the only documented
input.
verdict: SOUND — the documented input domain (apx_PyExc_<Name> tokens,
Opaque class handles, NULL) is fully minted; the null check precedes the
deref.

### exports.rs:521 [externC-decl]
claim: doc (exports.rs:520): "PyErr_Clear."
check: `err_clear()` (state.rs:365-367) — safe.
verdict: SOUND.

### exports.rs:526 [externC-decl]
claim: none.
check: `err_is_set()` + singleton mint; no deref.
verdict: SOUND.

### exports.rs:541 [externC-decl]
claim: doc (exports.rs:535-537): "apx exception tokens: ... each returns a
Str handle carrying the class name (interned per call — cheap and
identity-stable for the S0 raise path)."
check: the apx_exc! macro instantiates a SAFE fn (exports.rs:541 `pub extern
"C" fn $fn_name()`) calling `new_handle` — no unsafety at the site; the sheet
flags the macro-instantiated decls (lines 547-557). The "interned per call"
comment is inaccurate (each call mints a fresh handle — state.rs:242
comment says "interned per call" too; in practice it's fresh-mint-per-call,
identity NOT stable across calls). Not unsafety.
verdict: SOUND (no UB; record the comment inaccuracy: tokens are fresh mints,
identity-stable only per-call as the doc admits).

### exports.rs:563 [externC-decl]
claim: doc (exports.rs:559-561): "the REAL call-back, dispatched through the
registered runtime pycall (runtime_ctx). NULL callable => TypeError; NULL
return from the runtime => error state (already set by the bridge)."
check: site is the decl; the unsafe call is at :581.
verdict: NEEDS-PROOF (delegates to :581).

### exports.rs:581 [block]
claim: "f is the pycall seam ap-run's ce_bridge installed (PycallFn ABI,
OnceLock first-wins) and callable/args/kwds are live handles or ..." (the
comment is truncated in the sheet at "or" — the full comment at
exports.rs:579-581 reads "...are live handles or NULL (handled above)").
check: `f` is from `PYCALL.get()` (runtime_ctx.rs:41-43), installed ONCE by
ap-run's ce_bridge (ce_bridge.rs:84-93, `install_pycall` first-wins OnceLock
runtime_ctx.rs:36-38); the fn pointer is a Rust `extern "C"` fn, not C data —
its validity is guaranteed by the OnceLock install, so the call is sound
regardless of C caller. `callable` null-checked (exports.rs:575-578); `args`
may be NULL (legal — kwds-NULL convention); `kwds` may be NULL (the shim
routes it, apx_shim.c). The pycall ABI (runtime_ctx.rs:30) takes
(PyObjPtr,PyObjPtr,PyObjPtr) and returns PyObjPtr — calling with NULL args
is within the ABI's own contract (the runtime handler null-checks).
verdict: SOUND — the pycall pointer is a Rust-owned fn installed through a
OnceLock (not external C data); NULL arg handling is the ABI's own contract.

### exports.rs:586 [externC-decl]
claim: doc "PyObject_CallNoArgs (PyO3 emission set)."
check: body at :588.
verdict: NEEDS-PROOF (delegates to :588).

### exports.rs:588 [block]
claim: "SAFETY: forwarding to PyObject_Call with the same live callable (its ..."
(truncated; full at exports.rs:587-588: "its contract inherits the null-checks
and error handling below)").
check: forwards to PyObject_Call (audited :581), passing `py_none()` as args
and NULL kwds — both safe values; callable inherits PyObject_Call's
null-check at :575. No new unsafety.
verdict: SOUND.

### exports.rs:593 [externC-decl]
claim: doc "PyObject_CallOneArg (PyO3 emission set; arity-checked like
CPython)."
check: body at :597.
verdict: NEEDS-PROOF (delegates to :597).

### exports.rs:597 [block]
claim: "SAFETY: forwarding to PyObject_Call; the fresh 1-tuple handle was ..."
(truncated; full at exports.rs:596-597: "was minted above with one ref and
newref'd for the call").
check: `args` minted at exports.rs:594 (refcnt 1 via new_handle
state.rs:155-160), `ce_newref(args)` at :595 bumps to 2 — one ref for the
tuple payload, one handed to the runtime call (which DECREFs after use —
the pycall contract). `arg` (C-supplied) is stored BY VALUE into the Vec
as a handle — a minted-or-NULL pointer; NULL in the args tuple is
CPython-faithful (a NULL tuple slot is a caller bug on both runtimes, same
class as :307).
verdict: SOUND.

### exports.rs:602 [externC-decl]
claim: doc "PyObject_Vectorcall (minimal S1: kwnames NULL => positional
vector)."
check: site is the decl; body at :620.
verdict: NEEDS-PROOF (delegates to :620).

### exports.rs:620 [block]
claim: "SAFETY: forwarding to PyObject_Call; the args tuple was minted from ..."
(truncated; full at exports.rs:619-620: "from the caller's args array
(live handles), so the tuple is a valid fresh mint").
check: the actual unsafety is `std::slice::from_raw_parts(args, n)` at
exports.rs:612 — `args: *const PyObjPtr` is a C-owned array; `n` is
`nargsf` (the plain positional count when kwnames NULL, exports.rs:608).
If C passes `n > 0` with a `args` that is NULL, the guard at :609
(`args.is_null() || n == 0`) routes to `Vec::new()` — so NULL args with n>0
silently becomes an empty tuple (divergence, not UB — CPython requires
non-NULL args when nargs>0). Non-NULL args: the C caller's stack/array
must hold ≥ n PyObject* slots — the CPython Vectorcall contract, honored by
any extension using the header (the shim's apx_PyTuple_PackV passes a 64-slot
stack array, apx_shim.c:303-315). Within the documented C contract, sound.
verdict: SOUND — `from_raw_parts` is guarded against NULL; the n-bounded
read is the CPython Vectorcall caller contract (the one C caller in-tree is
the shim's fixed 64-array).

### exports.rs:638 [externC-decl]
claim: doc "apx_PyModule_AddFunctions backend: register + install the ns
marker."
check: body at :652.
verdict: NEEDS-PROOF (delegates to :652).

### exports.rs:652 [block]
claim: "name and m were null-checked above; m is a live minted module ..."
(truncated; full at exports.rs:651-652: "module handle (never freed), so the
deref is valid and the borrow short (worker-serialization protocol)").
check: null checks at exports.rs:644-646 precede; two payload borrows on m:
read-borrow at :653 (Module pattern match, released before the `else`/push)
and read-borrow again at :670 (module-name read for the MethodRecord push) —
sequential, not nested: sound. W1 covers the dispatch path. The
method_registry push at :663-678 is under the method_registry Mutex, not
held while any RefCell borrow lives (the block at :652-662 closes first).
verdict: SOUND.

### exports.rs:684 [externC-decl]
claim: doc "apx_PyType_FromSpec backend: normalized registration."
check: site is the decl; the transmutes are at :738/:746/:754.
verdict: NEEDS-PROOF (delegates to :738).

### exports.rs:738 [block]
claim: "tp_new came from the extension's PyType_Slot table; on S0 the tp_new
signature is already PyCFunction-shaped (see type_from_spec_normalized), so
the pun preserves the honored ABI."
check: `tp_new` is a `*mut c_void` (the PyType_Slot pfunc, apx_shim.c:281)
transmuted to `Option<PyCFunctionRaw>` — a fn-pointer-as-void* recovery. The
non-null guard (exports.rs:732-734) makes the `Some(ptr)` value a valid fn
pointer. CPython's tp_new slot is `PyObject *(*)(PyTypeObject*, PyObject*,
PyObject*)` while our PyCFunctionRaw is 2-arg — the same kwds-drop collapse
as api.rs:223, via the shim (apx_shim.c:281 passes `s->pfunc` void*). The
transmute of a non-null void* to a fn pointer of the same width/alignment
is a valid pun on the supported ABIs (function pointers and void* are
size/alignment-equivalent).
verdict: NEEDS-PROOF — pointer pun is layout-legal; the owed proof is the
same kwds-drop single-caller argument as api.rs:223 (verified: ce_bridge
is the only caller of the stored tp_new, ce_bridge.rs:234-236 + 269).

### exports.rs:738 [transmute]
claim: same as the block.
check: void* → fn-pointer reinterpretation (not a type-identity transmute;
`std::mem::transmute::<*mut c_void, Option<PyCFunctionRaw>>` — both 8 bytes
on all supported targets, same alignment). Layout-equivalence demonstrable.
verdict: NEEDS-PROOF (same kwds-drop proof owed as api.rs:223; the pun itself
is sound).

### exports.rs:746 [block]
claim: "tp_init came from the extension's PyType_Slot table; the InitRaw
(self, args, kwds) signature collapses to PyCFunctionRaw on S0, so the pun
preserves the ABI the caller already honors."
check: `*mut c_void` → `Option<InitRaw>` transmute with a non-null guard —
same layout-legal pun as :738, and InitRaw IS the 3-arg int-return shape
(ffi_types.rs:17-18), so this one is actually shape-correct (unlike the
api.rs:244 setter case) — the InitRaw pointer is later stored as a
SlotFn via api.rs:223's transmute (audited there).
verdict: NEEDS-PROOF (layout-legal; inherits api.rs:223's kwds-drop proof).

### exports.rs:746 [transmute]
claim: same as the block.
check: void* → InitRaw fn pointer, non-null guarded.
verdict: NEEDS-PROOF (same as :746 block).

### exports.rs:754 [block]
claim: "tp_dealloc came from the extension's PyType_Slot table; the pointer
is a valid fn compiled against our headers and the PyCFunctionRaw shape
preserves the honored (self, args) ABI."
check: `*mut c_void` → `Option<PyCFunctionRaw>` transmute with non-null
guard. The claim is accurate for the layout, BUT: CPython's tp_dealloc is
`void (*)(PyObject*)` (1 arg, void return) — not PyCFunctionRaw-shaped
(2 args, pointer return). Grep shows tp_dealloc is stored in SpecRecord
(slots.rs:139 `rec.tp_dealloc = tp_dealloc`) but NEVER CALLED anywhere in
ap-run (grep of `tp_dealloc` in ap-run: only the record field; ce_bridge
has no dealloc dispatch). So the mislabeled shape is inert today.
verdict: NEEDS-PROOF — claim text is inaccurate (1-arg void fn punned as
2-arg pointer fn); inert because no call path exists (verified by grep).
Proof owed: that no future dealloc dispatch uses the PyCFunctionRaw shape
(a correct one would need its own 1-arg void fn type).
fix: give tp_dealloc its own `DeallocRaw = unsafe extern "C" fn(PyObjPtr)`
type and store it under that (drop the PyCFunctionRaw pun).

### exports.rs:754 [transmute]
claim: same as the block.
check: see :754 [block].
verdict: NEEDS-PROOF.

### exports.rs:795 [externC-decl]
claim: doc "Spec-index escape for tests/bridge: the CLASS Value of a
FromSpec type."
check: `class_value_for_spec` (slots.rs:245-248) is a safe Mutex-guarded
lookup; `from_value` is safe. The fn being `unsafe` is a signature choice,
no internal unsafety.
verdict: SOUND.

### exports.rs:804 [externC-decl]
claim: doc "The shim's module-init runner re-export (C lives in apx_shim.c)."
check: site is the decl; the extern block + call at :808/:813.
verdict: NEEDS-PROOF (delegates to :813).

### exports.rs:808 [externC]
claim: doc (exports.rs:805-807): "apx_run_module_init is defined in C; this
count fn exists so the runtime can enumerate before probing. Backed by the
C static table through a tiny C helper below."
check: the `extern "C" { fn apx_c_init_count() -> c_int; }` declaration at
exports.rs:808-810 matches the C definition in apx_shim.c:349-351 (exact
signature, same crate binary via build). Declaration sites are inert; the
call is at :813.
verdict: SOUND.

### exports.rs:813 [block]
claim: "apx_c_init_count is defined in apx_shim.c (linked into this binary
by the build); calling the linked C-ABI fn with its exact ..." (truncated;
full at exports.rs:811-813: "...signature is a plain C call").
check: C symbol verified at apx_shim.c:349-351; the build links apx_shim.c
into the ap-ce staticlib (the module doc at apx_shim.c:1-7 + the crate's
build wiring). A no-arg `int -> int` C call with zero preconditions.
verdict: SOUND — the linked C fn is in-tree (apx_shim.c), signature
demonstrably exact.

### exports.rs:825 [externC-decl]
claim: doc (exports.rs:821-823): "The C payload block for a ce instance
handle (NULL when the spec has no payload / the handle is not a ce
instance)."
check: site is the decl; body at :833.
verdict: NEEDS-PROOF (delegates to :833).

### exports.rs:833 [block]
claim: "caller precondition — h is a live minted ce handle (the C callers
null-check per the apx header contract; handles are Box::into_raw'd and
never freed), so the deref is valid; the payload borrow is short."
check: null check at exports.rs:827-829 precedes; the non-null path derefs
a minted handle (W2). `payload_of` (crate::payloads) is a safe lookup.
The "C callers null-check" clause is aspirational but the fn itself null-
checks, so the site is self-guarded.
verdict: SOUND.

### exports.rs:847 [externC-decl]
claim: doc (exports.rs:843-845): "Register the runtime call-back (called
ONCE by ap-run's ce_bridge at first ce dispatch). Returns 0 on success, -1
when already installed with a different pointer."
check: SAFE fn wrapping `install_pycall` (runtime_ctx.rs:36-38, OnceLock
first-wins). No unsafety.
verdict: SOUND.

### exports.rs:858 [externC-decl]
claim: doc (exports.rs:855-856): "Attach the runtime-side instance Value
for a payload key (called by ap-run's ce_bridge at tp_new alloc)."
check: site is the decl; the unsafety lives in `clone_value_ptr` (:873).
verdict: NEEDS-PROOF (delegates to :873).

### exports.rs:873 [block]
claim: "v was null-checked by the caller and points at a runtime Value the
bridge owns for the call's duration, so the deref-and-clone is valid."
check: the caller `apx_set_instance_value` (exports.rs:858-865) null-checks
v at :859-861; the C contract (ce_bridge installs the call; ce_bridge.rs
attaches a &Value owned by the bridge's frame for the call's duration).
`&*v` read + clone is in-bounds for that duration. W1 single-threading
covers the lifetime claim.
verdict: SOUND — null-guard demonstrable in-crate; the "bridge owns for the
call's duration" clause is the ce_bridge contract (verified at
ce_bridge.rs:84-93, the installer).

### exports.rs:882 [externC-decl]
claim: doc (exports.rs:876-880): "Resolve the runtime Value behind a ce
instance handle ... Returns 0 on success (*out filled), -1 when the handle
has no attached runtime value."
check: site is the decl; body at :890.
verdict: NEEDS-PROOF (delegates to :890).

### exports.rs:890 [block]
claim: "h and out were null-checked above; h is a live minted handle, so
the payload deref is valid and the borrow is short (this arm only reads
the payload_key integer — no ownership crosses the borrow)."
check: null checks at exports.rs:884-885; the read-borrow at :891-894
extracts a `usize` and drops the borrow; `take_runtime_value` (value_map.rs:28-31)
is a safe Mutex op. No ownership crosses the borrow (a usize is copied).
verdict: SOUND.

### exports.rs:900 [block]
claim: "out was null-checked above and points at the caller's Value slot,
valid and aligned for the write (apx header contract)."
check: out null-checked at exports.rs:884; the write `*out = v` (exports.rs:900)
into the caller's `*mut Value` — a plain aligned store of a Value (a
cloned runtime value; `Value` is a Copy-ish enum of Gc/strings — Clone,
moved by value). No borrow, no re-entrancy; W1 covers any nested-call
scenario.
verdict: SOUND.

## crates/ap-ce/src/exports_containers.rs

Common facts for this module (verified once, cited below):
- W2: ap-ce mints `CeObject` via `Box::into_raw` (state.rs:155-161) and has NO
  free path for minted handles — the only `Box::from_raw` in the crate is
  PyEval_RestoreThread consuming its own SaveThread token
  (exports_method_mem.rs:613-630, exactly-once CPython contract). The tracing GC
  owns reclamation; `ce_xdecref` is count-only (state.rs:286-299).
- W1: ce dispatch is single-worker per interpreter, so the `payload` RefCell
  re-entrant borrow hazard on these paths cannot fire; the short-borrow claim
  is additionally structural (borrow drops at end of the `unsafe` block).
- `dict_of`/`list_of`/`tuple_items_of`/`list_items_of`/`type_name_of` all
  null-check first; non-dict/non-list receivers return `None` and callers
  surface the line-pinned SystemError (`bad_internal`), never a mis-deref.

### exports_containers.rs:48 [block]
claim: "h is non-null (checked above) and a live minted ce handle (Box::into_raw'd,
never freed), so the deref is valid; the payload RefCell borrow is short
(worker-serialization protocol, the markers.rs claim)."
check: null-check at :42; deref+borrow inside the block only; `d.clone()` clones
the `Gc<PyDict>` (cheap ref-bump, no re-entrant payload access, no calls into the
C API that could re-enter h). W1/W2 hold (module facts above). Every dict entry
in the file routes through dict_of, so wrong-type receivers cannot mis-deref.
verdict: SOUND.

### exports_containers.rs:63 [block]
claim: same W1/W2 boilerplate as :48.
check: the borrow `p` on h's payload is HELD while `to_value(*hh)` runs on nested
item handles (:67-70). Verified `to_value_impl` (value_conv.rs:14-95): every arm
either reads a payload of ANOTHER handle or does pure Gc clones / registry
lookups — none mutates h's payload, and no arm dispatches back into the C API.
Nested Tuple/List recursion keeps distinct handles. W1 independently covers any
hypothetical re-entrancy.
verdict: SOUND.

### exports_containers.rs:85 [block]
claim: same W1/W2 boilerplate.
check: clones the `Vec<CeHandle>` out of the borrow; no cross-handle calls under
the Ref; null-checked :79.
verdict: SOUND.

### exports_containers.rs:110 [block]
claim: same W1/W2 boilerplate (type_name_of local copy).
check: `type_name()` (state.rs) reads the handle's kind/name fields under a
short borrow; null-checked :104; used only for error-text rendering.
verdict: SOUND.

### exports_containers.rs:129 [block]
claim: "h is the live minted list handle this sync targets (the caller ...)"
(truncated in sheet; the fn doc: re-materialize a CePayload::List handle).
check: guarded `if let Some(CePayload::List(slot))` — a non-list handle is
skipped, not mis-deref'd; borrow_mut is end-of-block. BUT: grep shows
`sync_list_from_value` has NO callers anywhere in crates/ (dead code; the
in-place list family instead snapshots via `list_items_of` +
`borrow_mut`-write-back at :944-947, :1051, :1088, ...). Inert site.
verdict: SOUND (inert — dead helper; no call path to prove).
fix: delete or wire it; a live caller passing a non-list handle would silently
no-op (contract mismatch, not UB).

### exports_containers.rs:165 [externC-decl]
claim: none (fn is `unsafe extern "C"` but its body contains NO unsafe —
pure `new_handle`).
check: `new_handle` is safe (state.rs:155); CPython parity: PyLong_FromSsize_t
mint. No pointer use.
verdict: SOUND.

### exports_containers.rs:180 [externC-decl]
claim: none on the fn; relies on dict_of/v_of (audited :48 / value_conv).
check: `v_of(key)` on NULL/unconvertible key returns None → NULL out with no
error (CPython's GetItem masking contract, doc :176-178); hash-error masked via
err_clear (:188-192). No raw deref in body.
verdict: SOUND.

### exports_containers.rs:210 [externC-decl]
claim: none; "like GetItem but hash errors SET the error."
check: dict_key_hash sets the TypeError dialect (:149-152) on failure; NULL key
→ v_of None → -... returns NULL out (doc-consistent). No raw deref.
verdict: SOUND.

### exports_containers.rs:236 [externC-decl]
claim: none; "NULL `result` is a caller contract violation on CPython (it
crashes) — we return -1 + SystemError instead."
check: result null-checked (:241); `*result` pre-set NULL (:248) then written on
the present path (:261) — every return path leaves *result defined. Unconvertible
key returns -1 WITHOUT error state set (:253-254): divergence (CPython would
crash — strictly safer posture, documented in file header :15-20), not UB.
verdict: SOUND.

### exports_containers.rs:270 [externC-decl]
claim: none; C-string key NUL-termination is the CPython contract.
check: key null-checked (:271); `CStr::from_ptr` reads caller-owned static or
stack storage per the header contract (same class of precondition as api.rs:63,
documented in the file header as the apx contract).
verdict: SOUND.

### exports_containers.rs:291 [externC-decl]
claim: none; result/key contracts in doc.
check: result null-checked with pre-NULL write (:296-303); key null-checked
(:304); present-path write (:315). All paths leave *result defined.
verdict: SOUND.

### exports_containers.rs:328 [externC-decl]
claim: none.
check: `v_of(item).unwrap_or(Value::None)` (:336): a NULL/unconvertible item is
stored as None — CPython stores NULL as None for dict set (dict_set_item passes
NULL through as None after the hash check; key NULL is a caller bug both sides
treat as crash-unsafe). No raw deref; d.set on the Gc<PyDict> clone.
verdict: SOUND.

### exports_containers.rs:352 [externC-decl]
claim: none; KeyError carries the key's repr.
check: d.pop + repr rendering of the KEY value (:366) — no handle deref; KeyError
dialect matches the runtime exc_hier contract noted in the doc.
verdict: SOUND.

### exports_containers.rs:374 [externC-decl]
claim: none.
check: key null-checked (:375); CStr::from_ptr per header contract; forwards to
the audited PyDict_DelItem (:381).
verdict: SOUND.

### exports_containers.rs:381 [block]
claim: "forwarding to PyDict_DelItem; kv is a freshly minted Str [handle]..."
check: `h_from_value(&kv)` mints a live handle (from_value, state.rs) passed as
the key; dp is the caller's handle validated inside PyDict_DelItem via dict_of.
No pointer arithmetic, no aliasing.
verdict: SOUND.

### exports_containers.rs:387 [externC-decl]
claim: none.
check: body has no unsafe beyond the :381 forward (the CStr::from_ptr at :378
runs in the already-unsafe fn body, contract NUL-terminated).
verdict: SOUND.

### exports_containers.rs:405 [externC-decl]
claim: none.
check: NULL no-op documented (:384-386 "CPython crashes; strict superset");
drain via popitem on the Gc clone — no handle deref.
verdict: SOUND.

### exports_containers.rs:425 [externC-decl]
claim: none.
check: dict_key_hash raises the measured unhashable-key dialect; no raw deref.
verdict: SOUND.

### exports_containers.rs:432 [block]
claim: "forwarding to PyDict_Contains; kv is a freshly minted Str handle..."
check: same forwarding shape as :381 — fresh mint + validated receiver inside
the target.
verdict: SOUND.

### exports_containers.rs:439 [externC-decl]
claim: none.
check: body contains no raw deref (CStr at :429 in the unsafe fn body per
header contract; :432 forward audited).
verdict: SOUND.

### exports_containers.rs:472 [externC-decl]
claim: none; "1 popped / 0 missing / -1 error" doc.
check: mp null-checked (:440); both result writes guarded by
`!result.is_null()` (:456, :462); popped value minted fresh (strong ref out per
CPython PyDict_Pop). No raw deref.
verdict: SOUND.

### exports_containers.rs:480 [block]
claim: "result was null-checked above and points at the caller's [slot]..."
check: `*result = null` at :480 under the :478 guard; writing the caller's
PyObjPtr slot with the C ABI alignment is the PyDict_PopString contract
(*mut PyObjPtr out-param). Plain aligned store.
verdict: SOUND.

### exports_containers.rs:487 [block]
claim: "forwarding to PyDict_Pop; kv is a freshly minted Str handle..."
check: fresh mint + result passed through (PyDict_Pop re-guards it, :456/:462).
verdict: SOUND.

### exports_containers.rs:496 [externC-decl]
claim: none; "borrowed-or-new STRONG ref return (CPython returns borrowed; we
hand a new ref — INCREF-safe superset...)".
check: `ce_newref(r)` (:520) bumps the emulated refcount on the minted handle;
handles are never freed (W2), so the extra ref is a no-op on reclamation —
strictly safe. Unhashable-key raise dialect via dict_key_hash (:509).
verdict: SOUND.

### exports_containers.rs:527 [externC-decl]
claim: none; "-1 error / 0 inserted / 1 existing (strong ref in *result...)".
check: result null-checked + pre-NULL (:533-540); strong-ref mints on both
outcomes (:554, :559). No raw deref.
verdict: SOUND.

### exports_containers.rs:576 [externC-decl]
claim: none.
check: dict_list_of mints a fresh List-of-handles; every key minted via
h_from_value; wrong receiver → bad_internal (line-pinned SystemError per the
measured 3.14.7 dialect, file header :9-20). No raw deref.
verdict: SOUND.

### exports_containers.rs:585 [externC-decl]
claim: none.
check: values minted per item; values that fail to_value (unconvertible raw
mints) are skipped — matches the "ce DECREF discipline" note; no raw deref.
verdict: SOUND.

### exports_containers.rs:596 [externC-decl]
claim: none.
check: (k,v) tuple mints; dict_of-guarded; no raw deref.
verdict: SOUND.

### exports_containers.rs:615 [externC-decl]
claim: none.
check: d.len() on the Gc clone; dict_of-guarded. No raw deref.
verdict: SOUND.

### exports_containers.rs:624 [externC-decl]
claim: none.
check: fresh PyDict + copy loop over the Gc clone; no handle mutation. No raw
deref.
verdict: SOUND.

### exports_containers.rs:657 [externC-decl]
claim: none.
check: `v_of(other)` None → -1 WITHOUT error state (:662-664) — the unconvertible
source path (only reachable if `other` is NULL/uninitialized, a caller bug both
runtimes treat as fatal); dict path merges via Gc clone; non-dict path raises the
measured AttributeError 'keys' dialect. No raw deref.
verdict: SOUND.

### exports_containers.rs:680 [externC-decl]
claim: none.
check: body only contains the :683 forward.
verdict: SOUND.

### exports_containers.rs:683 [block]
claim: "PyDict_Merge re-validates both handles (live minted, never freed), so
forwarding the caller's (mp, other) unchanged is sound."
check: PyDict_Merge validates mp via dict_of and other via v_of — both safe
helpers; forwarding the raw PyObjPtr values (bitwise copies of the pointers,
no deref here) is sound.
verdict: SOUND.

### exports_containers.rs:694 [externC-decl]
claim: none; measured-text doc (:686-692).
check: outer dict/list/tuple/str arms all operate on Gc clones / Vecs; str pair
arm uses code-point chars matching measured CPython ("ab" -> ('a','b'), :812-826);
pair_of sets the bare TypeError on non-sequence items (:828-832). No raw deref.
verdict: SOUND.

### exports_containers.rs:842 [externC-decl]
claim: none; "CPython crashes on non-dict — we return 0 with the line-pinned
SystemError, strictly safer."
check: ppos null-checked (:848); cursor arithmetic on the snapshot `items`
(:855-860) — monotonic, no wraparound for i≥len (returns 0); pkey/pvalue writes
guarded; fresh mints + ce_newref (borrowed→new-ref, documented :838-840). No raw
deref.
verdict: SOUND.

### exports_containers.rs:882 [externC-decl]
claim: none; "negative or OOB => IndexError; NEGATIVE indexes also fail — the C
API does not wrap."
check: bounds check `i < 0 || i as usize >= items.len()` at :887; the fresh-mint
round-trip via to_value preserves item identity for convertible items (:892-895).
No raw deref.
verdict: SOUND.

### exports_containers.rs:906 [block]
claim: W1/W2 boilerplate (list_items_of).
check: null-checked :900; Vec<CeHandle> cloned out of the borrow; used by every
list entry below as the snapshot. No calls under the Ref.
verdict: SOUND.

### exports_containers.rs:917 [externC-decl]
claim: none; "NEW strong reference out" per CPython 3.13+ contract.
check: bounds :922; `ce_newref(r)` before handing out (:927) — the new-ref
contract is honored; no raw deref.
verdict: SOUND.

### exports_containers.rs:934 [externC-decl]
claim: none; "STEALS on success".
check: steal: slot replaced with the caller's handle, no INCREF (:943) — matches
CPython's PyList_SetItem steal; OOB/negative → IndexError :939-941. No raw deref.
verdict: SOUND.

### exports_containers.rs:956 [externC-decl]
claim: none.
check: snapshot len; dict_of-analogue guarded. No raw deref.
verdict: SOUND.

### exports_containers.rs:967 [externC-decl]
claim: none; "clamped like CPython (lo > hi => empty list; NO error on OOB)".
check: lo/hi clamped to [0,len] (:973-974); the slice guard `if lo < hi` makes
`items[lo..hi]` always in-bounds; negative bounds clamp to 0 matching CPython's
clamped GetSlice. No raw deref.
verdict: SOUND.

### exports_containers.rs:987 [externC-decl]
claim: none; "NULL value deletes the range; non-iterable value => TypeError
'can only assign an iterable'."
check: replacement from List/Tuple/Dict-keys or empty (NULL) (:1000-1014);
`out` built with `&items[..lo]` (lo≤len) + `&items[tail_from..]` where
tail_from = lo.max(hi) clamped ≤ len (:1020-1021) — both slices in-bounds for
all lo/hi inputs incl. reversed ranges; borrow_mut-write-back :1023. No raw
deref.
verdict: SOUND.

### exports_containers.rs:1042 [externC-decl]
claim: none; clamping measured table in doc (:1038-1040).
check: idx = (len+i).max(0) for i<0 else i.min(len) (:1048) — `insert(idx)`
always in [0,len]; steal of newitem (:1049). No raw deref.
verdict: SOUND.

### exports_containers.rs:1061 [externC-decl]
claim: none; "non-iterable => TypeError '<t>' object is not iterable".
check: List/Tuple/Dict/Str arms + measured type-mentioning TypeError (:1078-1083);
str extends char-by-char matching CPython list.extend("ab"); steal of items via
fresh mints. No raw deref.
verdict: SOUND.

### exports_containers.rs:1095 [externC-decl]
claim: none.
check: items.clear() + write-back; no raw deref.
verdict: SOUND.

### exports_containers.rs:1112 [externC-decl]
claim: none; "'<' not supported between instances..." measured mixed-type text.
check: sort_by over values with values_cmp (:1125-1133); error captured, Equal
ordering keeps the rest deterministic; pool.remove(pick) with pick∈[0,pool.len())
(:1144-1153). ADJACENT NON-UNSAFE BUG (noted, not the site's verdict): when any
item handle fails to_value, `vals.clear()` (:1120) makes the sorted result EMPTY
and the list is replaced by an empty list — silent data loss, not CPython
behavior (CPython sorts by raising on uncomparable pairs). No UB; correctness
finding for the owner.
verdict: SOUND (unsafe portion; flag the silent-empty-list bug separately).
fix: (owner) sort by comparing handles via to_value-or-raise instead of
discarding unconvertible items.

### exports_containers.rs:1164 [externC-decl]
claim: none.
check: items.reverse() + write-back; no raw deref.
verdict: SOUND.

### exports_containers.rs:1179 [externC-decl]
claim: none.
check: each item `ce_newref`'d into the fresh tuple (strong refs, CPython
PyList_AsTuple contract) (:1184-1191); tuple minted fresh. No raw deref.
verdict: SOUND.

### exports_containers.rs:1221 [externC-decl]
claim: none; "clamped, lo > hi => () (measured incl. negatives)".
check: same clamp shape as :967 on the tuple snapshot; slice guard `lo < hi`
(:1229); in-bounds guaranteed. No raw deref.
verdict: SOUND.

### exports_containers.rs:1240 [externC-decl]
claim: none; "n C args (array form; varargs cross in the shim's
apx_PyTuple_PackV)".
check: n<0 → SystemError :1241-1246; `from_raw_parts(args, n)` guarded by
`args non-null && n>0` (:1248-1254) — the only in-repo caller is
apx_PyTuple_PackV (apx_shim.c:300-316) with a 64-slot stack array and n≤64;
the CPython contract for external callers is an n-element args array (same as
CPython's PyTuple_Pack). The read is in-bounds under the documented contract.
verdict: SOUND.

## crates/ap-ce/src/exports_errtb.rs

### exports_errtb.rs:173 [externC-decl]
claim: none on the alias; the installed fn's contract is documented at
ce_bridge.rs:612-614 ("fills the caller's FrameBuf; each row is written by
value into the buffer").
check: `FrameQueryFn` is only ever installed with `runtime_frame_query`
(ce_bridge.rs:89, installer at :615) — verified its body respects the contract:
writes ≤ cap rows via `*out.rows.add(i)` with n = min(rows.len(), cap)
(ce_bridge.rs:640-646), sets out.len = n. The alias itself is inert (no unsafe in
the type).
verdict: SOUND.

### exports_errtb.rs:186 [externC-decl]
claim: none on the alias; "(raised, target) -> 1 when raised IS target or
derives from it."
check: installed with `runtime_exc_matches` (ce_bridge.rs:90, :652-714): nulls
handled (:656), CStr::from_ptr on both args reads caller-owned CStrings
(raised/target from `&str` via CString::new at the call sites in this file,
e.g. :253-256) — NUL-termination guaranteed by CString.
verdict: SOUND.

### exports_errtb.rs:191 [externC-decl]
claim: none on the alias; "(dotted name, base-or-NULL, members-or-NULL) -> key,
usize::MAX on failure."
check: installed with `runtime_new_exception` (ce_bridge.rs:91, :716+): NULL
name → err_set + usize::MAX (:724-726); CStr reads of the non-null args
contract-guaranteed NUL-terminated.
verdict: SOUND.

### exports_errtb.rs:195 [externC-decl]
claim: none on the alias ("Describe an exception instance Value... Implemented
as a small ABI over the runtime").
check: grep: no OnceLock/ installer for DescribeFn and no call sites anywhere in
crates/ — the alias is declared but never installed or invoked (dead type).
Inert; no UB possible.
verdict: SOUND (inert — unused ABI alias).
fix: (owner) remove or install+use it; as shipped it is documentation-only.

### exports_errtb.rs:235 [block]
claim: "f is ap-run's installed frame-query fn (FrameQueryFn ABI, OnceLock
first-wins); it fills at most buf.cap rows into the CAP-slot storage behind
buf.rows, so callee writes stay in-bounds."
check: f = runtime_frame_query (ce_bridge.rs:89/615) — verified it writes exactly
n = min(len, cap) rows at rows.add(i), i < n ≤ cap, into the caller's buffer
(ce_bridge.rs:640-646). The storage is `Vec::with_capacity(CAP)` and `buf.rows`
points at its (valid-but-uninit) first slot during the call — the callee
initializes [0, len) before set_len (next site). In-bounds: demonstrated.
verdict: SOUND.

### exports_errtb.rs:242 [block]
claim: "storage backs CAP FrameRow slots and buf.len was clamped to CAP by the
check above, so every element in [0, buf.len) was initialised by the callee and
set_len is sound."
check: clamp `if buf.len > CAP { buf.len = CAP }` at :236-238 precedes the
set_len; the callee (ce_bridge.rs:645) sets out.len = n = min(rows.len(), cap)
≤ CAP; `with_capacity(CAP)` guarantees capacity ≥ CAP so set_len(≤CAP) is
in-bounds for capacity; initialization of [0, len) is the callee's documented
contract and verified at its only install site.
verdict: SOUND.

### exports_errtb.rs:256 [block]
claim: "f is the matches fn ap-run installed (MatchesFn ABI); r and t [are
NUL-terminated CStrings alive for the call]."
check: r/t are `CString` locals (:253-254), NUL-terminated and alive across the
call; the callee runtime_exc_matches (ce_bridge.rs:652-714) null-checks, does
CStr::from_ptr + to_string_lossy — no read past NUL; returns c_int. Both arms
(installed-or-fallback) covered: no runtime → :259-260 exact-name fallback.
verdict: SOUND.

### exports_errtb.rs:271 [externC-decl]
claim: none ("msg pre-rendered by the shim; class from the token handle").
check: pure forward to apx_PyErr_Format_s; no raw deref in the body.
verdict: SOUND.

### exports_errtb.rs:278 [externC-decl]
claim: none.
check: msg null-checked → "" (:279-283); CStr::from_ptr on non-null is the
header contract (shim renders into a heap buffer, apx_shim.c PyErr_Format
dispatcher). No raw deref.
verdict: SOUND.

### exports_errtb.rs:294 [ufn]
claim: "callers pass exc as a live minted ce handle (PyExc_* token or Opaque)
or null (handled below); the payload RefCell borrow is short
(worker-serialization protocol)."
check: null → "Exception" (:295-297); deref at :299 guarded by that check; the
Opaque arm calls runtime_ctx::class_name_of (:304) — a runtime lookup that does
not re-enter the handle's payload RefCell (verified: class_name_of reads the
class registry/attrs, not ce payloads); W1 covers any residual re-entrancy.
Dead-branch note: the `match o.ob_type` fallback (:312-315) returns
"Exception" in both arms — a smell, not an unsafety.
verdict: SOUND.

### exports_errtb.rs:329 [externC-decl]
claim: "Read the S0 class WITHOUT consuming (take + re-set is atomic here —
single-threaded mutator, per the S0 thread contract)."
check: err_take + immediate err_set re-arms the indicator (:335-338); under W1
(ce dispatch single-worker per interpreter, 02.09 P2) no concurrent worker can
observe the indicator between take and set. If W1 were violated the window is
still a data race on the thread-local err state, not memory UB.
verdict: SOUND (relies on W1, cited).

### exports_errtb.rs:350 [externC-decl]
claim: none on the fn (doc: given may be class token or instance).
check: given/exc null-checked (:351-353); deref of `given` at :354-355 guarded;
Opaque arm via class_name_of + name fallback (:361-367); unrecognized payload →
SystemError -1 (:368-374). No unguarded deref.
verdict: SOUND.

### exports_errtb.rs:391 [externC-decl]
claim: "MOVES the error into the three slots (new references) and clears the
indicator."
check: errtb_take moves the rich state (:396); NULL branches write NULL into the
out slots guarded per-pointer (:398-406); present branch mints fresh handles +
ce_newref each (:423-425) then writes guarded (:426-434). tb_h = py_none() —
documented honest degradation (:418-422). No raw deref.
verdict: SOUND.

### exports_errtb.rs:439 [externC-decl]
claim: "moves the three back INTO the indicator."
check: exc null → errtb_clear (:441-444); class resolved via the audited
:294 helper; val: NULL → empty message (:448-451); non-null deref at :453
GUARDED by the :449 null-check; tb deliberately unused (:440). No unguarded
deref.
verdict: SOUND.

### exports_errtb.rs:496 [externC-decl]
claim: "NULL slots pass through untouched." + the :512 block claim "h is
non-null (checked above) and a live minted ce handle... payload RefCell borrow
is short (worker-serialization protocol)".
check: `if exc.is_null() || val.is_null() { return; }` (:501) guards the `*exc`
/ `*val` reads at :504-505 (CPython contract: these are valid PyObject**
out-params, non-null here); `e` null → return (:506); `*v_h` deref at :515-520
guarded by `!v_h.is_null()` at :511; write-back `*val = new_v` at :540 is the
caller's slot (non-null, checked :501). No unguarded deref.
verdict: SOUND.

## Summary

Verdict counts (156 sites):
| verdict | count |
|---|---|
| SOUND | 117 |
| NEEDS-PROOF | 36 |
| UNSOUND | 3 |

Notable cross-cutting findings (full detail in the sections above):
0. THREE UNSOUND sites (null-deref / wrapped-length UB on documented
   CPython inputs): exports.rs:143 PyFloat_AsDouble (no null check on o;
   CPython returns NaN + TypeError on NULL), exports.rs:205
   PyUnicode_AsUTF8AndSize (same: NULL object input is a CPython-documented
   call shape, UB here), exports.rs:183 PyUnicode_FromStringAndSize
   (negative n wraps via `n as usize` into from_raw_parts, giant-length
   heap read). One-line fixes in-section; add the guards.
1. tp_init ABI transmute family (api.rs:223, exports.rs:746, 738): the probe
   extensions compile tp_new/tp_init against the FULL 3-arg CPython shapes
   (tests/ce-s1/payload.c:32 `Box_new(cls, args, kwds)`, :42
   `Box_init(self, args, kwds)`; pydantic_core.c:72). The bridge calls the
   transmuted 2-arg pointer (ce_bridge.rs:269) and reinterprets the int
   return as a pointer word (ce_bridge.rs:274). The 3rd-arg-drop is
   ABI-harmless on SysV/aarch64 and all probes `(void)kwds`, but the kwds-drop
   invariant is not machine-enforced — any future extension using kwds breaks.
   Kept NEEDS-PROOF in the transmute sections; the proof owed is a
   documented "kwds is always NULL in S1" contract at the slot call site.
2. tp_dealloc transmute (exports.rs:754): 1-arg void fn punned as 2-arg
   pointer-return fn; inert (no dealloc dispatch exists, slots.rs:171 note
   "nothing Python-visible enters the dict"; ap-run grep = record field only).
   NEEDS-PROOF with fix: dedicated DeallocRaw type.
3. Setter transmute (api.rs:244): 3-arg int-return punned as 2-arg
   pointer-return; `setter_at` (slots.rs:290) has ZERO callers — setters
   registered but never wired; inert. NEEDS-PROOF with fix: wire setters
   through an InitRaw-shaped 3-arg arm.
4. C9-safety gc_gate.rs:39 fn-ptr transmute (ap-obj): NOT in this 156-site
   chunk (that site is in ap-obj, audited in its own sheet); no GC-hook
   seam appears in ap-ce part 1.
5. PyDict_GetItemRef NULL-result strict-superset (exports_containers.rs:236)
   and PyDict_Next non-dict safe-noop (:842): documented divergences,
   strictly safer than CPython, not unsound.
6. PyList_Sort unconvertible-item data loss (exports_containers.rs:1112,
   adjacent non-unsafe bug): unconvertible handles → vals.clear() → list
   silently emptied. Correctness finding, flagged in-section.
7. PyUnicode_AsUTF8AndSize / apx_BytesData / apx_errtb_obj_text leak
   NUL-terminated copies per call (exports.rs:205 Box::leak at :683-685
   region; errtb :1039, :1101): documented process-lifetime posture, bounded
   by call count; memory leak by design, no unsoundness.
8. PyErr_ExceptionMatches take-then-re-set window (exports_errtb.rs:329):
   relies on W1 worker-serialization; a violation is a data race on the
   thread-local err state, not memory UB.

Placeholder/generic SAFETY-comment list (boilerplate reused verbatim across
many sites — the W1/W2 handle-layer boilerplate):
- "h is a live minted ce handle (the C callers null-check per the apx header
  contract; handles are Box::into_raw'd and never freed), so the deref is
  valid; the payload borrow is short." — repeated ~15x in exports.rs
  (state.rs:257, :276, :292, :307; exports.rs:143, 205, 288, 307, 331, 358,
  833; ...)
- "h is non-null (checked above) and a live minted ce handle ... the payload
  RefCell borrow is short (worker-serialization protocol, the markers.rs
  claim)." — repeated ~10x in exports_containers.rs (:45, :60, :82, :107,
  :903) and value_conv.rs:19.
- The "markers.rs claim" pointer: markers.rs no longer holds that claim
  (post-02.09 it retired); the citation is stale but the invariant itself
  (W1) is real per the 02.09 P2 decision.
- api.rs:63 carries an explicit "AUDIT: verify" marker in its own SAFETY
  comment (cstr NUL-termination precondition).
- "forwarding to PyDict_* / PyFrame_GetVar; kv/name_h is a freshly minted
  Str handle" — the forwarding-argument pattern (exports_containers.rs:380,
  :431, :486; exports_errtb.rs:893) — each verified target re-validates.
