# Dict-parity decision document — the compiler-architectural mechanism

Investigation line: gh #579 (comment posted with this document). Session:
2026-12-24. Machine: Apple M2 Ultra, 24 cores, CPython oracle 3.14.7.
All antipythony numbers below are freshly measured this session on `main`
@ `9a73a9ad` unless explicitly cited from a committed artifact; the
micro-prototype lives in `.scratch/dict_probe_proto/` (Rust, standalone —
no production code touched).

---

## 1. WHERE the dict cost actually lives, per lane

### 1.1 Fresh lane table (p09 `dict.getitem_32k`, median-of-3 process runs)

| lane | ns/op | vs CPython |
|---|---|---|
| CPython 3.14.7 | 33.0 | 1.00 |
| tree interpreter (`run`) | 101.4 | 0.33 |
| AOT binary, gh#579 fast path ON | 184.3 | 0.18 |
| AOT binary, `APX_NO_AOT_DICT_FAST=1` | 250.9 | 0.13 |

(get 180.9/149.4; iter 76.7/.. — direction matches the committed
`.scratch/aot_p09_after_gh579.json`; today's main is somewhat slower than
that artifact's window, ratios are the usable signal.)

### 1.2 JIT tree lane: NOT the global dict, NOT only boxing — measured

The #579b negative result (issuecomment-8029908125) already killed
"seam call" as the JIT answer. This session decomposed the rest with a
hoisting probe (`/Volumes/tmp/apwt/invest_dict_decomp.py` — `_DICT`/`_KEYS`
read into locals once, then the same getitem loop):

| variant | CPython | tree interp | AOT (fast ON) |
|---|---|---|---|
| getitem via globals (`_KEYS`/`_DICT` per iter) | 36.0 | 98.8 | **185.2** |
| getitem, names hoisted to locals | 35.7 | 98.0 | **104.1** |
| hoisted + `s += d[k]` (no `is not None`) | 34.1 | 64.8 | 104.8 |

Reading:

- **JIT tree lane: global-name re-resolution is NOT the dominant term.**
  CPython pays ~0 ns for it (adaptive specialization turns the global load
  into a near-free inline-cache hit) and the tree interpreter pays ~1 ns
  (the #66 `glob_cache` epoch-validated single-slot cache already absorbed
  it: 98.8 → 98.0 is noise). The JIT lane's ~100 ns is the dict probe
  machinery itself plus per-element loop dispatch, not name lookup.
- **AOT lane: name resolution IS ~80 ns/op of the 185.** Hoisting the two
  globals into locals drops the AOT getitem row from 185 → 104 ns/op
  (1.8x) with zero codegen changes — the emitted body re-enters
  `apjit_h_load_global` → `lookup_name_pub` → `Frame::lookup` (locals
  borrow, free-cells, parent chain, class-ns, glob_cache, then
  `try_get_str_decidable` under a `try_lock`) per `_KEYS`/`_DICT` read.
  The kill-switch A/B confirms the same split: with the fast path OFF,
  global-shaped 254 vs hoisted 166 ns.
- **Boxing**: the `hoisted_add` row (no `is not None` consumer) drops the
  tree lane 98 → 65 ns but leaves AOT at ~104 — consistent with the tree
  lane still cloning/branching on boxed `Value`s in its loop body while the
  AOT fast path already write-throughs a single boxed handle per access.

### 1.3 AOT lane: what does the 104 ns (hoisted, fast ON) consist of?

Count what CPython does that we don't (`dict.rs` `get_i64_raw_unboxed`
via `apjit_h_subscript_aot`, runtime.rs:2738):

CPython 3.14 `BINARY_OP_SUBSCR_DICT` specialized path: load `ma_keys`,
inline cached-hash `DKIX` probe over a compact `(hash, key, value)` array,
done — ~20-25 ns of dict work, everything else in its 33 ns is loop
dispatch. The fixer's ~3.7x-floor estimate (≈120 ns vs 33 ns) is
**confirmed by this session's A/B**: fast-ON getitem_32k = 184 ns with the
globals slop included, ~104-124 ns hoisted; minus native-loop overhead
(~10 ns; loop-only CPython = 12.2 ns/iter) the seam call is ~90-115 ns
of dict machinery vs CPython's ~22 ns ≈ **4-5x**, matching the estimate.

What we pay that CPython doesn't, per access, on the fast path:

1. **One `Mutex::try_lock` + guard (`lock_state_bounded` shape)**
   (`dict.rs:1197`). An uncontended std Mutex acquire/release on this
   class of core is ~8-15 ns; it also serializes the compiler's loads.
2. **Two-level indirection**: `indices: Vec<isize>` → `entries:
   Vec<Option<Entry>>` → per-entry `Option` discriminant + key `Value`
   match (`dict.rs:1202-1244`) vs CPython's single flat
   `PyDictKeysEntry` array. Two dependent cache-line loads where CPython
   has one, plus a tag match on a 16-byte `Value` (niche-packed,
   `value.rs:1363`).
3. **Boxed write-through**: the hit returns `RawI64Get::Hit(raw, v.clone())`
   — a `Gc` refcount bump for the value handle (`runtime.rs:2766`).
4. **The hash**: `hash_i64` is identity for smis (hash.rs:346), same as
   CPython — not a differentiator.
5. The seam call itself (~3-5 ns, register args) — real but small; the
   #579b A/B already proved removing the *boxed* half of the seam changes
   nothing in the JIT lane, and in the AOT lane the typed seam's remaining
   floor is items 1-3, not the call.

### 1.4 The module-frame question (gh #578 shape)

Module-level dict loops pay a global-dict re-resolution per access in the
TREE lane too, but the measured #578 closeout showed the remaining 2x
function-vs-module gap exists in **CPython as well** (structural global-dict
representation). This session's decomposition adds the compiler-lane
precision: in the AOT lane it's not structural, it's an *emission* choice —
the module loop re-emits `LoadGlobal` per iteration, and hoisting to a local
slot buys 1.8x. CPython's adaptive interpreter gets this for free (globals
inline cache); our AOT lane can get it at compile time (see §3.4).

---

## 2. Candidate mechanisms, ranked by compiler-architectural fit

### (a) D2 published-descriptor inline probe — fit: GOOD for AOT, GOOD for wasm (with a native-wasm probe), but the design doc under-claims wasm

The Stage-D docs (STAGE-D-PLAN.md §7, D2.md §10) mark the WasmGC emission
of the probe NOT-VERIFIED and guess "the helper pair alone" is the natural
wasm form. That guess is **wrong in the good direction**: WasmGC structs
give *fixed-offset field loads* (`StructGet` with a constant field index),
i32/i64 array loads (`ArrayGet` on a packed i64 array), and 64-bit
integer arithmetic — exactly the operations the D2 probe needs. The probe
is a pure arithmetic loop over `mask/slots/keys/vals` (D2.md §5); it needs
no machine-code patching, no branch emission tricks, no absolute addressing.
A `smi_probe(desc: ref $smi_desc, key: i64) -> i64` prelude function written
in raw `wasm_encoder` instructions is a 1:1 transliteration of the CLIF
shape, and — unlike CLIF — the wasm version needs no helper *pair*: the
gate/epoch discipline is only needed because native compiled code and the
runtime mutate concurrently without a shared lock. The wasm module is
single-threaded today (`ap-codegen-wasm` emits no shared memory), so the
probe can read the published arrays directly with the epoch check riding
the existing bump-on-write contract.

What wasm does NOT allow: *inline* emission of a per-site probe inside an
arbitrary lowered function body is actually fine (wasm functions are just
instruction streams — a local probe loop inlines exactly like CLIF), but
*self-modifying/patched* code (CPython's computed-goto trick, inline-cache
patching) is impossible. D2 needs none of that: it's static codegen over a
published descriptor. **The "wasm has no machine-code emission" objection
does not apply to this design.** The real wasm constraint is different:
the descriptor must be exposed as a WasmGC struct the prelude can access —
which means the smi tier's arrays must live in GC-managed wasm structs
(they already would under Plan-03's representation) or in imported linear
memory. Both are expressible.

Fit verdict: same mechanism serves native + wasm; admission at runtime
(D2's fail-closed `enter`) or compile time (see (b)); NOT-DOABLE does not
apply.

### (b) Compile-time type inference → typed dict opcode (no guard, no side-exit) — fit: BEST on the AOT lane, bounded on the general case

What exists: `crate::infer::infer` (infer.rs:92) produces `Mono(Dict,
IntI64)` facts but ONLY from runtime feedback snapshots (`CellSnapshot`,
feedback.rs:298), which the AOT build never has (`emit_cfg_into_object`
receives none — D2.md §1 documents this exactly; region.rs:655
`mono_dict_int_site` reads snapshots thread-locals set only on JIT tier-up
paths). The #579 seams are the *runtime-admission* version of this idea.

What a compiler can add instead: a **static, feedback-free shape analysis**
at the CFG level:

- `for k in <local list>` + `d[k]` where `d` is a local whose only writes
  are smi-literal/smitten-int stores — provable today from the lowered CFG
  for a meaningful slice of hot loops (the p09 workloads are exactly this
  shape modulo the globals).
- Emitted code: the inline probe directly, with the **boxed fallback edge
  kept but never taken** for the proven shape — same fail-closed posture,
  so correctness never depends on the proof, only the speed does.

The honest limitation: Python loops read receivers from parameters,
attributes, and globals; a feedback-free proof covers the narrow slice.
The right architecture is therefore (b) feeding (a): static analysis admits
what it can prove at build time; the D2 runtime-gated probe (or a one-byte
descriptor check the emitted code does before the probe — 2 loads) covers
the rest. This is a normal AOT compiler shape (static fast path + checked
slow path), not a JIT trick, and it fits wasm identically (the check is a
`RefTest`/struct-field compare).

### (c) Slot-based locals for module frames — fit: WRONG ROOT, already superseded for this cost

The #578 refusal (global visibility) stands: module names must live in the
globals dict because `exec`, `globals()`, `import *`, and cross-module
mutation are all observable. But this session's measurement (§1.2) shows
the AOT lane's global cost is NOT structural: it is per-iteration
`LoadGlobal` emission. The compiler-level fix that preserves all semantics
is **loop-invariant name hoisting at the emit stage**: a name that no
instruction in the loop body stores (as a global of this module) and that
no `Call` inside the loop can rebind can be loaded once before the loop
into a temp slot — CPython's own `LOAD_GLOBAL` adaptive specialization is
the runtime equivalent, and every check it elides we can prove at compile
time from the CFG (calls inside the loop are the only escape hatch; a body
containing any call just doesn't get hoisted, fail-closed). This kills the
measured 80 ns/op without touching the globals dict at all. It also
applies verbatim to the wasm lane (module namespace reads are
`GlobalGet`s — hoisting one `GlobalGet` out of a loop is free win there
too).

Verdict: do NOT do slot-based module locals (breaks visibility); do the
narrower, semantics-preserving emit-stage transform instead.

### (d) Hidden-class / shape inference from compile-time type feedback — fit: NOT-DOABLE as specified

CPython's 3.14 dict specialization and V8-style hidden classes are runtime
*measurement* machines: they pay profiling + tier-up so the hot path can
assume a shape. A compiler that receives no runtime feedback (the AOT
build's actual contract, D2.md §1) cannot know which dicts are smi-keyed
at any site; "type feedback recorded at compile time" is a contradiction
in the AOT endgame — there is nothing to record from. The honest versions
are: (i) PGO — run once under the interpreter, dump `CellSnapshot`s, feed
the AOT build (a real architecture, but a new pipeline: snapshot
serialization + version-stamping + staleness policy; a multi-session
project, worth its own issue, not this one); or (ii) the D2 admission gate,
which IS the runtime-feedback version and already designed. Verdict on
(d) as stated (compile-time type feedback, no runs): NOT-DOABLE — the
information does not exist at compile time in an AOT-only world. The PGO
variant is a separate, viable future lane.

---

## 3. Recommendation and ranking

**Recommended: (b)+(a) as one mechanism — static-admission inline probe on
the D2 descriptor — with (c-as-hoisting) as the cheap companion.**

| candidate | effort | expected win (evidence) | risk | wasm |
|---|---|---|---|---|
| (a) D2 inline probe, runtime-gated | 2-3 sessions (D2.md's own line budget: 450-650 ap-obj + 250-350 codegen) | AOT getitem → 30-60 ns/op band (D2.md G5 projection); THIS session's micro-benchmark: inline probe 1.5 ns vs seam-shaped call+try_lock 7.3 ns per access on M2 Ultra — the ~6x floor delta is real and measured | 13-item miscompile register in D2.md §8 (all pinned/gated) | YES — WasmGC struct/array loads express the probe 1:1; single-threaded wasm needs no reader gate |
| (b) static CFG admission feeding (a) | +1-2 sessions on top of (a) (CFG write/escape analysis over existing lower_fn output) | admits the hot-loop slice with zero per-access gate cost; upgrades (a)'s worst case | proof bugs → slow, not wrong (fallback edge retained) | identical emission both backends |
| (c') loop-invariant global hoist at emit | 1 session (one CFG pass in clif.rs/wasm lower.rs + kill switch) | measured TODAY: AOT getitem 185 → 104 ns/op (1.8x) with a manual hoist; the transform automates exactly this | only escape hazard is calls in loop body (fail-closed: don't hoist) | YES — same pass on `GlobalGet` |
| (d) hidden-class at compile time | NOT-DOABLE (no information at build time); PGO variant = separate issue ≥3 sessions | — | — | — |

### The prototype (this session): the D2 open question answered

`.scratch/dict_probe_proto/probe.rs` (standalone rustc build, committed
separately, `[unsafe-ok: none]` — it contains `unsafe` raw-pointer loads
**only inside the prototype**, mirroring what emitted CLIF/wasm would do
against a published descriptor). Three shapes, 32k-entry smi dict,
median-of-9, M2 Ultra:

| shape | ns/access |
|---|---|
| A: seam-shaped call + `Mutex::try_lock` + two-level `Vec<Option<Entry>>` probe (today's AOT fast path, faithfully modeled incl. the out-of-line call and lock) | **7.3** |
| B: inline descriptor probe (D2 §5 CLIF shape, inlined, no call, no lock) | **1.5** |
| C: B + the D2 enter/exit gate pair (two out-of-line calls + epoch check) | **2.2** |

Reading: the D2 design doc's open question — does the inline probe beat the
seam floor enough to justify Stage D — is answered **yes, ~3.3x per access
with the gate, ~4.9x without**. With the gate (C), a dict op costs ~2.2 ns
of machinery; CPython's dict op is ~20-25 ns. The probe is not the
bottleneck anywhere in the endgame lanes once the descriptor exists; the
gate protocol costs ~0.7 ns — cheap enough that the D4 "hoist enter out of
the region" follow-up is optimization, not necessity.

Caveats stated honestly: this models the access machinery, not the full
seam (boxing write-through adds back ~2-4 ns); it is single-threaded (the
gate's contention behavior is not exercised — that is G4's job); the
7.3 ns shape A figure is *lower* than the real AOT lane's ~104 ns hoisted
per-op because the real lane also pays the boxed `Value` round trip, the
`smi_terminal` kill-switch check, and call overhead — which is exactly why
the projected full-loop win (30-60 ns band) is much less than 5x of 104.

### Sequencing recommendation

1. **(c') global hoist first** (1 session, both backends, no new runtime
   surface): 1.8x on AOT dict rows measured today; also helps every
   non-dict global-reading loop.
2. **(a) D2 land next** (2-3 sessions, native first): gates per D2.md
   (G1-G5); measured floor says the G5 exit criterion (≥5x on getitem,
   30-60 ns/op) is reachable.
3. **(b) static admission** after D2 proves the descriptor (adds a
   compile-time arm that skips the gate where provable; also the natural
   home for the wasm-side probe, which needs no gate at all today).
4. **(d) closed as NOT-DOABLE** in its literal form; file PGO as its own
   issue if the owner wants the feedback-driven arm later.
5. **wasm dict access**: file as the D2-wasm follow-up — the probe
   transliterates, but the smi tier arrays must be reachable from WasmGC
   structs, which touches the Plan-03 representation boundary and is a
   design task, not a port.

## 4. Biggest blocker

**The globals/receiver plumbing in the AOT lane**: the inline probe
delivers ~2 ns accesses, but the measured AOT loop spends ~80 ns/op
re-resolving `_KEYS`/`_DICT` through the full name-resolution chain
because `emit_cfg_into_object` has no IC and no hoisting. Without (c'),
D2's win on realistic module-driven probes is capped near what #579
already got. That is why (c') is sequenced first.

## 5. NOT-DOABLE verdicts

- (d) compile-time hidden-class/type-feedback for AOT: **NOT-DOABLE** —
  no feedback exists at build time in the compiler endgame; the PGO
  pipeline is the only route to that information and is a different
  architecture (serialize runtime snapshots into the build).
- (c) slot-based module locals: **NOT-DOABLE as specified** (breaks global
  visibility semantics per gh #578); the narrower loop-invariant hoist
  achieves the same measured win without the semantic break.
- (a) and (b): **doable**, (a) is the existing design and its core open
  question is now answered by measurement (§3 prototype).
