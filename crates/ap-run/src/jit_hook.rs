//! Leaf 02.05a — the JIT entry hook + tier-dispatch seam.
//!
//! This module owns everything 02.05a adds to ap-run so that interp.rs
//! keeps its minimal single-dispatch-arm diff (hottest-file rule): tier
//! mode resolution (run_module init seam + APX_TIER env fallback), the
//! HostCallbacks implementation over the real interpreter surfaces, the
//! per-function JIT compile cache, and `jit_call_body` — the lowered fast
//! path `call_function` routes tier-eligible function bodies through.
//!
//! Tier-0-native discipline (ap-codegen-native/runtime.rs): everything
//! stays BOXED. The JIT executes the same cfg::Func → clif lowering the
//! codegen tests pin; host callbacks route every Python-visible operation
//! through the exact interpreter surfaces the tree-walker uses
//! (eval_binop/eval_compare/lookup_name/attr_get/call_value/…), so
//! observable bytes are identical by construction — the transparency
//! differential (tests/corpus/tier1-transparency/, C-31) verifies it per
//! probe in both modes.
//!
//! Fail-closed: a function whose body the cfg lowering rejects
//! (CodegenError::Unsupported) falls back to the tree-walker; the reason
//! is cached per function so the lowering attempt happens once. The
//! fallback table is reported under APX_TIER_DEBUG=1 and recorded in the
//! leaf report — fallback-by-table is the accepted v1 shape per
//! SPLIT-02.05.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ap_codegen_native::cfg;
use ap_codegen_native::clif::{compile_tier1, JitFunc};
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_codegen_native::tierup;
use ap_obj::dict::RawI64Get;
use ap_obj::exc::PyException;
use ap_obj::value::Value;

use crate::frame::{CellSlot, FnEntry, Frame, Interpreter, Loc};
use crate::interp::attr_get_public;

// ===========================================================================
// Tier mode (the seam state)
// ===========================================================================

/// P09 tier-1 Stage C: the mono-key probe-cache kill-switch (A/B + gate
/// runs). Default ON; APX_DICT_PROBE_CACHE=0 routes the dict-specialized
/// subscript/d.get helpers to the locked `get_hashed` verbatim (the
/// Stage-B body), byte-identical.
pub fn probe_cache_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("APX_DICT_PROBE_CACHE")
            .map(|v| v != "0")
            .unwrap_or(true)
    })
}

/// Which execution tier function bodies route through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierMode {
    /// Tree-walker only (the historical executor; `--tier 0`).
    Tree,
    /// Function bodies route through the JIT baseline (tier-0-native).
    Jit,
    /// Adaptive: == Jit while no tier-1 exists (C-31: adaptive must be
    /// invisible today; the seam exists so tier-1 hooks in later without
    /// touching this dispatch again).
    Adaptive,
    /// fast-path leaf 00-infra/02: function bodies whose lowering to flat
    /// bytecode succeeded execute through ap_run::bytecode_interp's
    /// dispatch loop; everything else falls back to the tree-walker.
    /// `--tier bytecode` / APX_TIER=bytecode. Default OFF (Tree) — a
    /// toggle-off run never touches the bytecode path.
    Bytecode,
}

impl TierMode {
    /// Whether function bodies should attempt the JIT route.
    pub fn jit_enabled(self) -> bool {
        matches!(self, TierMode::Jit | TierMode::Adaptive)
    }

    /// fast-path leaf 02: whether function bodies should attempt the flat
    /// bytecode dispatch route (mutually exclusive with the JIT route —
    /// the dispatch arm checks this BEFORE jit_enabled; `--tier jit` and
    /// `--tier bytecode` are distinct modes).
    pub fn bytecode_enabled(self) -> bool {
        matches!(self, TierMode::Bytecode)
    }
}

// ===========================================================================
// fp-rollout 03: per-function tier dispatch seam
// ===========================================================================
//
// `TIER_MODE` above is ONE thread-local mode for the whole run. That makes
// the bytecode↔tier1 composition unreachable: `call_function` checks the
// bytecode arm first, so a function body is always routed the same way.
//
// This seam adds an EXPLICIT per-function override, resolved by function
// identity (the FnEntry's `Arc<FnDef>` pointer — the same cache key both
// dispatch arms already use, so no source-marker parsing and no heuristic
// that could silently misroute). The override table is process-global and
// built ONCE from a single validated spec string:
//
//     APX_TIER_SEAM_OVERRIDE="bytecode:outer,adaptive:mid,bytecode:inner"
//
// Shape: comma-separated `tier:name` entries, tier ∈ {`bytecode`,
// `adaptive`, `tree`}, `name` = a plain module-level function's `__name__`.
// A malformed spec is a LOUD error (`init_tier` prints every rejection and
// the run aborts with a nonzero rc) rather than a silent fallback. Names
// that do not resolve to exactly ONE module-level def are also rejected —
// duplicate names (nested defs / same-named defs in different scopes) are
// ambiguous and therefore refuse to route. No default flips: with no spec
// (the normal case, every existing gate) `tier_override()` returns None and
// the one-mode-per-run dispatch is byte-for-byte unchanged.
//
// The exec counters below count every overridden call by its EFFECTIVE
// tier; `report_line` emits `[TIER-SEAM-STATS]` when the override table is
// non-empty, so a mixed chain that silently tree-walks cannot pass an
// exercise gate.

/// A dispatch tier chosen for one function by the explicit override spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamTier {
    Bytecode,
    Adaptive,
    Tree,
}

impl SeamTier {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "bytecode" => Some(Self::Bytecode),
            "adaptive" | "jit" => Some(Self::Adaptive),
            "tree" | "0" => Some(Self::Tree),
            _ => None,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Bytecode => "bytecode",
            Self::Adaptive => "adaptive",
            Self::Tree => "tree",
        }
    }
}

/// The installed override table: function-identity pointer → chosen tier.
/// `OnceLock` makes it process-global (all worker threads read the same
/// table) and immutable after `init_tier`; `None` = no overrides installed.
static TIER_SEAM: std::sync::OnceLock<HashMap<usize, SeamTier>> = std::sync::OnceLock::new();

/// gh #569: NAME-keyed mirror of the same table. The pointer key assumes the
/// def Arc resolved at install time is the one the call path reaches; on
/// linux the three-way seam tests showed the install resolving correctly
/// ("[TIER-SEAM] installed 3 per-function overrides") while EVERY seam
/// counter stayed 0 and the bytecode layer ran 93 execs - i.e. the executing
/// entry pointed at a different Arc than the one keyed at install. Lookup
/// falls back to the def NAME (install already refuses ambiguous names).
static TIER_SEAM_BY_NAME: std::sync::OnceLock<HashMap<String, SeamTier>> =
    std::sync::OnceLock::new();

/// Resolved-name debug mirror: function name → (tier, fn_id), used only by
/// the diagnostic line so each hot function's effective tier is observable
/// without guessing from counters.
static TIER_SEAM_NAMES: std::sync::OnceLock<Vec<(String, SeamTier, usize)>> =
    std::sync::OnceLock::new();

/// Per-effective-tier exec counters (relaxed; diagnostic-only).
static SEAM_BYTECODE_EXECS: AtomicU64 = AtomicU64::new(0);
static SEAM_ADAPTIVE_EXECS: AtomicU64 = AtomicU64::new(0);
static SEAM_TREE_EXECS: AtomicU64 = AtomicU64::new(0);

/// The diagnostic knob proving the mixed chain ran (independent of
/// `APX_TIER_STATS` so a byte-only gate can opt in separately).
fn seam_stats() -> bool {
    std::env::var("APX_TIER_SEAM_STATS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Install the override table from a validated spec. Called once from
/// `init_tier` AFTER the module registry is published (see
/// `install_tier_seam`), never on a background thread. `bad` collects every
/// rejected entry so a typo is loud instead of a silent no-op.
fn install_tier_seam(spec: &str, registry: &crate::interp::FnRegistry) -> Result<(), String> {
    let mut raw: Vec<(String, SeamTier)> = Vec::new();
    let mut bad: Vec<String> = Vec::new();
    for (i, part) in spec.split(',').enumerate() {
        let part = part.trim();
        if part.is_empty() {
            bad.push(format!("entry {i}: empty"));
            continue;
        }
        let Some((tier_s, name)) = part.split_once(':') else {
            bad.push(format!("entry {i}: expected 'tier:name', got {part:?}"));
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            bad.push(format!("entry {i}: empty function name"));
            continue;
        }
        let Some(tier) = SeamTier::parse(tier_s.trim()) else {
            bad.push(format!(
                "entry {i}: unknown tier {:?} (expected bytecode|adaptive|tree)",
                tier_s.trim()
            ));
            continue;
        };
        raw.push((name.to_string(), tier));
    }
    // Resolve each name against the MODULE-LEVEL registry by exact name.
    // Ambiguity (two entries with the same name) is refused, not guessed.
    let mut table: HashMap<usize, SeamTier> = HashMap::new();
    let mut names: Vec<(String, SeamTier, usize)> = Vec::new();
    for (name, tier) in &raw {
        let matches = registry
            .entry_ids()
            .into_iter()
            .filter(|id| registry.entry(*id).is_some_and(|e| e.def.name == *name))
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            bad.push(format!(
                "name {name:?} resolved to {} module-level defs (expected exactly 1)",
                matches.len()
            ));
            continue;
        }
        let Some(entry) = registry.entry(matches[0]) else {
            bad.push(format!("name {name:?}: registry entry vanished"));
            continue;
        };
        let ptr = Arc::as_ptr(&entry.def) as usize;
        table.insert(ptr, *tier);
        names.push((name.clone(), *tier, ptr));
    }
    if !bad.is_empty() {
        return Err(format!(
            "APX_TIER_SEAM_OVERRIDE rejected: {}",
            bad.join("; ")
        ));
    }
    names.sort_by(|a, b| a.0.cmp(&b.0));
    let by_name = names
        .iter()
        .map(|(n, t, _)| (n.clone(), *t))
        .collect::<HashMap<String, SeamTier>>();
    let _ = TIER_SEAM.set(table);
    let _ = TIER_SEAM_NAMES.set(names);

    let _ = TIER_SEAM_BY_NAME.set(by_name);
    Ok(())
}

/// True when an explicit per-function override table is active.
pub fn tier_seam_active() -> bool {
    TIER_SEAM.get().is_some_and(|t| !t.is_empty())
}

/// Resolve the effective tier for one function. `None` = follow the
/// run-wide mode (TIER_MODE), which is the default for every existing gate.
pub fn tier_override(entry: &crate::frame::FnEntry) -> Option<SeamTier> {
    let ptr_hit = TIER_SEAM
        .get()
        .and_then(|table| table.get(&(Arc::as_ptr(&entry.def) as usize)).copied());
    if ptr_hit.is_some() {
        return ptr_hit;
    }
    // gh #569 fallback: same-name def reached through a different Arc.
    TIER_SEAM_BY_NAME
        .get()
        .and_then(|m| m.get(entry.def.name.as_str()).copied())
}

/// Count one overridden call by its effective tier.
pub fn note_seam_exec(tier: SeamTier) {
    match tier {
        SeamTier::Bytecode => {
            SEAM_BYTECODE_EXECS.fetch_add(1, Ordering::Relaxed);
        }
        SeamTier::Adaptive => {
            SEAM_ADAPTIVE_EXECS.fetch_add(1, Ordering::Relaxed);
        }
        SeamTier::Tree => {
            SEAM_TREE_EXECS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// One-line exercise report, emitted from `report_line` when the override
/// table is active (and enabled by APX_TIER_SEAM_STATS or APX_TIER_STATS).
/// Per-function rows name the function, its assigned tier, its identity
/// (fn_id) and the exact number of executed calls from the matching tier's
/// counter, so a silent fallback cannot masquerade as a mixed chain.
pub fn seam_stats_line() -> Option<String> {
    if !tier_seam_active() || (!seam_stats() && !tier_stats()) {
        return None;
    }
    let bc = SEAM_BYTECODE_EXECS.load(Ordering::Relaxed);
    let jit = SEAM_ADAPTIVE_EXECS.load(Ordering::Relaxed);
    let tree = SEAM_TREE_EXECS.load(Ordering::Relaxed);
    let names = TIER_SEAM_NAMES.get().map(Vec::as_slice).unwrap_or(&[]);
    let mut line =
        format!("[TIER-SEAM-STATS] bytecode_execs={bc} adaptive_execs={jit} tree_execs={tree}");
    // Total per-layer counters are aggregated; per-function rows show the
    // resolved identity + assigned tier so the chain shape is explicit.
    // Individual per-function counts are reported by the per-tier layer
    // counters (BC-STATS / TIER-STATS / TIERUP-STATS), not duplicated here.
    for (name, tier, ptr) in names {
        line.push_str(&format!(" | {name}={}@{ptr:x}", tier.as_str()));
    }
    Some(line)
}

thread_local! {
    /// The process tier mode, set once by run_module (or env fallback).
    static TIER_MODE: std::cell::Cell<TierMode> =
        const { std::cell::Cell::new(TierMode::Tree) };
    /// Per-function compiled cache: def-pointer → compiled JIT entry
    /// (None = fallback table — the lowering attempt happens once per
    /// function).
    static JIT_CACHE: RefCell<HashMap<usize, Option<Arc<JitEntry>>>> =
        RefCell::new(HashMap::new());
    /// 02.09b P6: this thread's mutator-census capture slot (its census
    /// entry's Arc<AtomicUsize> — installed by gcsupport at worker/main
    /// census registration). The set/clear seams in jit_call_body mirror
    /// the thread-local CAPTURE_POINT into it so the COLLECTING thread can
    /// walk every mutator's JIT frames, not only its own.
    static CAPTURE_MIRROR: std::cell::RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>> =
        const { std::cell::RefCell::new(None) };
}

/// 02.09b P6: install this thread's census capture-slot mirror (called from
/// gcsupport::install / install_worker_thread after ap_gc::register()).
pub fn set_capture_mirror(slot: std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    CAPTURE_MIRROR.with(|m| *m.borrow_mut() = Some(slot));
}

/// Audit 2026-11-28 finding 7: the jit_call_body seam's unwind guard. The
/// capture-point protocol (set / call / clear) is linear; a panic inside the
/// called JIT body unwinds past the clears and leaves a stale frame pointer
/// in BOTH the per-thread CAPTURE_POINT and this thread's census mirror —
/// either one makes the next GC fp-chain walk read a dead frame. Drop clears
/// both; on the linear path the explicit clears also run (idempotent), so
/// the guard costs one thread-local write per exit and nothing else.
struct CaptureAndMirrorGuard;

impl Drop for CaptureAndMirrorGuard {
    fn drop(&mut self) {
        ap_gc::clear_capture_point();
        CAPTURE_MIRROR.with(|m| {
            if let Some(slot) = m.borrow().as_ref() {
                slot.store(0, std::sync::atomic::Ordering::Release);
            }
        });
    }
}

/// One cached JIT compilation for a function.
struct JitEntry {
    jit: JitFunc,
    /// Total slot count the compiled code indexes (cfg num_locals; temps
    /// alias locals 1:1 in the current lowering — see the leaf report).
    num_slots: u32,
    /// 02.05c: the lowered cfg's per-slot name table (local_names) — the
    /// slot bridge needs it to sync body locals (params only before).
    local_names: Vec<String>,
    /// JIT-CALLSITE-SEAM feasibility spike (env-gated, APX_CALL_PLAN=1):
    /// the slot bridge's name table precomputed ONCE at compile time —
    /// `slot_names_for(entry, &local_names)` is a per-call O(params+locals)
    /// Vec<String> rebuild with one heap alloc per name (the def-call floor's
    /// allocation share). Built lazily on the first spike-gated call after
    /// compile (entry.def.params is immutable from then on). When absent
    /// (kill switch off, or the first call) the plain route rebuilds —
    /// byte-identical to pre-spike behavior by construction.
    call_plan_names: std::cell::RefCell<Option<std::sync::Arc<Vec<String>>>>,
    /// 02.05e: the installed tier-1 fast-path entry (None until the
    /// background driver's compile completes and a call boundary installs
    /// it). The twin for the call is THIS entry's own `jit` baseline (the
    /// deterministic Risk-5 lowering makes the compiler's cfg clone slot-
    /// identical). Execution contract: tierup::call_fast(fast_ptr, &jit, ctx).
    tier1_fast: std::cell::Cell<*const u8>,
    /// 02.05c/02.05e failed-tier-up-disables: a tier-1 compile error (or a
    /// region-less body) marks DISABLED in the driver's state machine and
    /// the tier-up probe never fires again for the body (pon's
    /// failed-tier-up-disables discipline).
    tier1_failed: std::cell::Cell<bool>,
    /// The lowered cfg, retained for the driver's enqueue path (the
    /// compiler compiles from a clone — deterministic lowering, Risk-5).
    cfg: cfg::Func,
    /// 02.05d thrash backoff: the function's deopt state word (deopt.rs
    /// table cell), cached at tier-1 install so the per-call dispatch
    /// gate is ONE relaxed load. None until a tier-1 exists (a boxed-only
    /// body has no fast path to gate).
    deopt_word: std::cell::RefCell<Option<&'static std::sync::atomic::AtomicU64>>,
}

/// Resolve the tier mode from an explicit flag, falling back to APX_TIER,
/// then Tree. Called once from run_module (the init seam).
pub fn init_tier(explicit: Option<&str>) {
    // gh #358 PA-lite: pin the auto-promote policy + explicit-mode
    // suppression BEFORE the mode resolves (a rejected APX_AUTO_PROMOTE
    // value aborts the run loudly, APX_DICT_BULK_FACE-validation
    // precedent). Explicit = --tier CLI flag or APX_TIER env, including
    // an explicit tree/0 — an opt-in knob keeps its literal meaning.
    init_auto_promote(explicit.is_some() || std::env::var_os("APX_TIER").is_some());
    // Amendment A-4 (gh #352): resolve the opt-in perf-mode profile.
    // CLI --perf (perf_flag seam) wins over APX_PERF_MODE=1; both default
    // OFF — byte-exact strict mode stays the DEFAULT and the gate. A
    // malformed env value aborts loudly (opt-in knobs keep their literal
    // meaning — the APX_AUTO_PROMOTE precedent).
    let perf_cli = crate::perf_flag::take();
    let perf_env = match std::env::var("APX_PERF_MODE") {
        Ok(v) if v == "1" || v.eq_ignore_ascii_case("true") => true,
        Ok(v) if v.is_empty() || v == "0" || v.eq_ignore_ascii_case("false") => false,
        Ok(v) => {
            eprintln!("antipythony: error: invalid APX_PERF_MODE value {v:?} (expected 1 or 0)");
            std::process::exit(2);
        }
        Err(_) => false,
    };
    ap_codegen_native::perf_mode_flags::init(perf_cli || perf_env);
    let mode = match explicit {
        Some(m) => parse_tier(m).unwrap_or(TierMode::Tree),
        None => std::env::var("APX_TIER")
            .ok()
            .and_then(|m| parse_tier(&m))
            .unwrap_or(TierMode::Tree),
    };
    TIER_MODE.with(|t| t.set(mode));
    // PC stage 3 (plans/pc-stage3-region-loop) C4 kill-switch init seam
    // (leaf 03 owns the wiring; the env read lives HERE — the
    // APX_NO_RAW_GETITEM precedent: APX_ knobs are read ONCE at tier
    // init, surfaced to codegen through its own API surface, never
    // re-read at compile/emit time). APX_NO_FUSED_FORLOOP=1 forces
    // call_eligible_in_fused_loop -> false everywhere: the region.rs
    // :554 Call/DictGet blanket governs byte-identically and no fused
    // for-loop region forms (the kill-switch A/B is a merge gate).
    ap_codegen_native::region::set_fused_forloop_kill_switch(
        std::env::var("APX_NO_FUSED_FORLOOP").as_deref() == Ok("1"),
    );
    // PERF-R1 ghoist kill-switch + globals-epoch wiring (the APX_NO_* env
    // read ONCE at tier init, jit_hook.rs:438 precedent). APX_NO_GHOIST=1
    // disables the loop-invariant global hoist in cfg::lower_fn (the
    // AOT-build process never runs tier init; ap-cli's build verb reads
    // the same knob itself). The epoch fn reaches the executing frame's
    // globals dict through HostState — the same surface jit_lookup_global
    // resolves names against — so the hoisted values re-validate on the
    // Frame::lookup glob_cache epoch contract.
    ap_codegen_native::ghoist::set_ghoist_kill_switch(
        std::env::var("APX_NO_GHOIST").as_deref() == Ok("1"),
    );
    ap_codegen_native::runtime::set_globals_epoch_fn(Some(globals_epoch_for_ghoist));
    // gh #428: wire the tier-1/adaptive explicit-raise converter so a JIT
    // raise chains the interpreter's in-flight exception exactly like the
    // tree Raise arm (see install_inflight_chain / raise_with_context_impl).
    install_inflight_chain();
    // 02.05g (gate-run finding): the baseline JIT's subscript read was a
    // fail-closed stub — any JIT-routed body reading info["..."] /
    // seq[i] SystemError'd. Route it through the exact tree-walker
    // surface (methods::subscript_get), flattened to the (class, msg)
    // string form the codegen seam reconstructs Python exceptions from.
    // Install once per process; the fn pointer is pure (no interpreter
    // state captured — subscript_get is a free function over Values).
    ap_codegen_native::runtime::set_host_subscript_get(|o, k| {
        match crate::methods::subscript_get(o, k) {
            Ok(v) => Ok(v),
            Err(crate::Flow::Raise(ev)) => {
                // Identical rendering to flow_to_py + str_args: rebuild the
                // ExceptionValue and reuse its py_str (byte-identical to
                // the tree-walker's exception text).
                let class = intern_class(&ev.class);
                let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
                Err(format!(
                    "{}: {}",
                    ev.class,
                    probe.py_str().unwrap_or_default()
                ))
            }
            Err(_) => Err("SystemError: non-raise Flow in JIT subscript".to_string()),
        }
    });
    // P09 tier-1 Stage A: the dict-specialized subscript read — the JIT's
    // h_subscript dispatches here off a MONO (Dict, IntI64|Str) feedback
    // cell. The closure mirrors methods::subscript_get's dict arm exactly:
    // py_hash once (the unhashable TypeError carries the same CPython
    // phrasing via the same helpers), NaN-key identity scan (V053), then
    // get_hashed; a miss raises KeyError(key) — the same ExceptionValue the
    // tree-walker builds, so py_str's repr rendering (and therefore the
    // parked text) is byte-identical. The (class, msg) flattening below is
    // the same rendering the generic seam produces from the Flow::Raise.
    ap_codegen_native::runtime::set_host_subscript_dict(Some(|o, k| {
        // Tag gate: only Value::Dict routes here (the dispatch key is the
        // recorded (Dict, _) tag pair); defensive re-check keeps a stale
        // mono cell from taking this path after a type flip.
        let Value::Dict(d) = o else {
            return Err(format!(
                "TypeError: 'subscript_dict' dispatch got non-dict {}",
                o.type_name()
            ));
        };
        // Unhashable keys: the same TypeError the dict arm of
        // subscript_get raises (V043 phrasing; shared helpers).
        let h = match ap_obj::ops::hash(k) {
            Ok(h) => h as u64,
            Err(_) => {
                let inner = crate::methods::first_unhashable_type(k)
                    .unwrap_or_else(|| crate::methods::key_type_name(k));
                return Err(format!(
                    "TypeError: cannot use '{}' as a dict key (unhashable type: '{}')",
                    crate::methods::key_type_name(k),
                    inner
                ));
            }
        };
        // gh #392: identity-before-equality for NaN keys — CPython's
        // lookdict pointer terminal, anchor form (see methods::subscript_get,
        // the same scan the tree-walker runs before get_hashed).
        if matches!(k, Value::Float(f) if f.is_nan()) {
            for (kk, v) in d.items() {
                if let Some((ka, qa)) = ap_obj::dict::nan_identity_pair(&kk, k) {
                    if ka == qa {
                        return Ok(v);
                    }
                } else if crate::interp::value_is_pub(&kk, k) {
                    return Ok(v);
                }
            }
        }
        // P09 tier-1 Stage C2: the MULTI-KEY probe cache first — the
        // 32k-distinct-key loop shapes the mono-key cache serves at 0%.
        // Smi keys only; the answer (a raw smi) is reboxed on serve. On
        // a miss/not-admitted the mono-key cache (repeated-key shapes)
        // and then the locked helper run EXACTLY as before, so KeyError
        // and every non-smi class keep their byte-exact rendering below.
        // APX_DICT_PROBE_CACHE=0 disables the whole ladder (A/B+gates).
        // gh #358 W1 (F-B): Int keys whose magnitude fits i64 route
        // through the RAW terminal first (the p09 shape's Big keys are
        // OUTSIDE the Smi/Str cache admission entirely — the ladder
        // cannot serve them, only re-derive the verdict through the
        // boxed replay machinery). Abstain (undecidable entry class /
        // contention / kill-switch) falls through UNCHANGED to the
        // ladder + locked path below.
        if let Value::Int(i) = k {
            if let Some(raw) = i.to_i64() {
                if raw < (ap_obj::int::SMI_MIN as i64) || raw > (ap_obj::int::SMI_MAX as i64) {
                    match d.get_i64_raw_arm(raw, h) {
                        Ok(Some(v)) => return Ok(v),
                        Ok(None) => {
                            let probe =
                                crate::exc_hier::ExceptionValue::new("KeyError", vec![k.clone()]);
                            return Err(format!(
                                "KeyError: {}",
                                probe.py_str().unwrap_or_default()
                            ));
                        }
                        Err(()) => {}
                    }
                }
            }
        }
        if probe_cache_enabled() {
            if let Some(smi_v) = d.mk_probe_get_hashed(k, h) {
                return Ok(Value::Int(ap_obj::Int::Smi(smi_v)));
            }
        }
        // P09 tier-1 Stage C: the mono-key probe cache (the boxed path's
        // lock-free terminal). Same contract as get_hashed (hash
        // pre-validated above; V053 NaN scan already done); Smi/Str keys
        // take the epoch-validated row, everything else is the locked
        // probe verbatim. APX_DICT_PROBE_CACHE=0 disables (A/B + gates).
        if probe_cache_enabled() {
            match d.probe_cache_get_hashed(k, h) {
                Some(v) => Ok(v),
                None => {
                    let probe = crate::exc_hier::ExceptionValue::new("KeyError", vec![k.clone()]);
                    Err(format!("KeyError: {}", probe.py_str().unwrap_or_default()))
                }
            }
        } else {
            match d.get_hashed(k, h) {
                Some(v) => Ok(v),
                None => {
                    // KeyError rendering: ExceptionValue::py_str prints the
                    // REPR of args[0] for KeyError — building the identical
                    // ExceptionValue the tree-walker raises keeps the text
                    // byte-exact ("KeyError: <repr(key)>", same py_str).
                    let probe = crate::exc_hier::ExceptionValue::new("KeyError", vec![k.clone()]);
                    Err(format!("KeyError: {}", probe.py_str().unwrap_or_default()))
                }
            }
        }
    }));
    // 02.05c: the membership seam (`a in b`) — same pattern; the JIT'd
    // h_compare routes CMP_IN/CMP_NOTIN through interp::contains.
    ap_codegen_native::runtime::set_host_contains(|o, k| match crate::interp::contains(o, k) {
        Ok(has) => Ok(has),
        Err(crate::Flow::Raise(ev)) => {
            let class = intern_class(&ev.class);
            let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
            Err(format!(
                "{}: {}",
                ev.class,
                probe.py_str().unwrap_or_default()
            ))
        }
        Err(_) => Err("SystemError: non-raise Flow in JIT contains".to_string()),
    });
    // pp2-tier1: the subscript WRITE seam (`d[k] = v`) — the dict.build
    // loop shape's assign_target lowers to StoreSubscript; route through
    // the exact tree-walker surface (methods::subscript_set), same
    // (class, msg) flattening as the reader above.
    ap_codegen_native::runtime::set_subscript_set_fn(Some(|o, k, v| {
        match crate::methods::subscript_set(o, k, v.clone()) {
            Ok(()) => Ok(()),
            Err(crate::Flow::Raise(ev)) => {
                let class = intern_class(&ev.class);
                let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
                Err(format!(
                    "{}: {}",
                    ev.class,
                    probe.py_str().unwrap_or_default()
                ))
            }
            Err(_) => Err("SystemError: non-raise Flow in JIT subscript store".to_string()),
        }
    }));
    // P09 tier-1 Stage B: the AUGMENTED-assignment VALUE seam — the JIT's
    // h_augop routes through the SAME shared body the tree-walker's
    // AugAssign arm calls (aug_binop_value: the S-03-26 in-place protocol,
    // list += aliasing, __iX__ first), so boxed-tier aug semantics are
    // byte-identical with tier-0. op is the BinOp encoding table.
    ap_codegen_native::runtime::set_host_augop(Some(|op, cur, rhs| {
        let bop = match op {
            ap_codegen_native::runtime::OP_ADD => ap_ir::expr::BinOp::Add,
            ap_codegen_native::runtime::OP_SUB => ap_ir::expr::BinOp::Sub,
            ap_codegen_native::runtime::OP_MUL => ap_ir::expr::BinOp::Mul,
            ap_codegen_native::runtime::OP_DIV => ap_ir::expr::BinOp::Div,
            ap_codegen_native::runtime::OP_FLOORDIV => ap_ir::expr::BinOp::FloorDiv,
            ap_codegen_native::runtime::OP_MOD => ap_ir::expr::BinOp::Mod,
            ap_codegen_native::runtime::OP_POW => ap_ir::expr::BinOp::Pow,
            ap_codegen_native::runtime::OP_MATMUL => ap_ir::expr::BinOp::MatMul,
            ap_codegen_native::runtime::OP_LSHIFT => ap_ir::expr::BinOp::LShift,
            ap_codegen_native::runtime::OP_RSHIFT => ap_ir::expr::BinOp::RShift,
            ap_codegen_native::runtime::OP_BOR => ap_ir::expr::BinOp::BitOr,
            ap_codegen_native::runtime::OP_BXOR => ap_ir::expr::BinOp::BitXor,
            ap_codegen_native::runtime::OP_BAND => ap_ir::expr::BinOp::BitAnd,
            _ => return Err("SystemError: unknown JIT aug op".to_string()),
        };
        match crate::interp::aug_binop_value_pub(bop, cur, rhs) {
            Ok(v) => Ok(v),
            Err(crate::Flow::Raise(ev)) => {
                let class = intern_class(&ev.class);
                let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
                Err(format!(
                    "{}: {}",
                    ev.class,
                    probe.py_str().unwrap_or_default()
                ))
            }
            Err(_) => Err("SystemError: non-raise Flow in JIT augop".to_string()),
        }
    }));
    // fused-loop leaf 18: the MONO-CALL fast lane. The extended route's
    // h_call_mono face routes admitted Call sites through jit_call_mono
    // (the dispatch shortcut with the per-call def-shape guard + the
    // exact jit_call bail arm). Unwired (kill switch is compile-side:
    // APX_OSR_MONO_CALL=0 refuses the ADMISSION, so no face swap is
    // emitted), but install unconditionally so a pinned admission keeps
    // serving.
    ap_codegen_native::runtime::set_host_call_mono(Some(jit_call_mono));
    // P09 tier-1 Stage B: the FUSED d.get seam — the cfg-level DictGet
    // inst runs the EXACT terminal the tree fused arm (issue #39) runs:
    // enter_call parity, then `d.get(&k).unwrap_or(dv)`. A receiver that
    // is NOT a dict at runtime falls through to the GENERIC composed
    // route (attr mint + call_value) — the tree fused arm does exactly
    // this (`if let Value::Dict(d) = eval(...)` with a fall-through),
    // so `os.environ.get(...)`-style receivers with real .get methods
    // keep their composed semantics (the fused lowering commits to the
    // shape statically because the receiver is a Name; the runtime type
    // check lives HERE).
    // The non-dict fallback (receiver whose runtime type has a real
    // .get — os.environ etc.): the composed route with the EXECUTING
    // frame, byte-identical with the tree generic path. ctx rides in so
    // the frame/interp come from the executing JIT body's HostState.
    ap_codegen_native::runtime::set_host_dict_get_fallback(Some(|ctx, o, k, dv, dst| {
        let interp = {
            let h = host(ctx);
            h.interp.clone()
        };
        let m = crate::interp::attr_get_public(&interp, o, "get").map_err(flow_to_py)?;
        let m = m.ok_or_else(|| {
            PyException::new(
                "AttributeError",
                format!("'{}' object has no attribute 'get'", o.type_name()),
            )
        })?;
        let frame = {
            let h = host(ctx);
            h.frame.clone()
        };
        let v =
            crate::interp::call_value_frame_pub(&interp, &frame, &m, &[k.clone(), dv.clone()], &[])
                .map_err(flow_to_py)?;
        ctx.slots[dst as usize] = v;
        Ok(())
    }));
    ap_codegen_native::runtime::set_host_dict_get_method(Some(|o, k, dv| {
        let Value::Dict(d) = o else {
            // Non-dict receiver: h_dict_get routes to the fallback seam.
            return Err("\u{0}FALLBACK".to_string());
        };
        // gh #266: an unhashable key must raise CPython's dict-key TypeError
        // (the V043 phrasing — the SAME construction interp::contains' Dict
        // arm and the composed call_method terminal raise), not answer
        // as-if-missing (PyDict::get maps a hash failure to None). The flat
        // string is the seam's error channel; h_dict_get splits "Class: msg".
        // Non-TypeError hash failures keep their own class+text.
        if let Err(herr) = ap_obj::ops::hash(k) {
            if herr.class == "TypeError" {
                let outer = crate::methods::key_type_name(k);
                let inner =
                    crate::methods::first_unhashable_type(k).unwrap_or_else(|| outer.clone());
                return Err(format!(
                    "TypeError: cannot use '{}' as a dict key (unhashable type: '{}')",
                    outer, inner
                ));
            }
            return Err(flow_flat(&crate::Flow::from_py(herr)));
        }
        let interp = crate::interp::current_interp_for_bindings_pub();
        interp.enter_call().map_err(|f| flow_flat(&f))?;
        // gh #266: the raise-carrying shared terminal — an unhashable key
        // raises the dict-key TypeError rendered through the JIT string
        // boundary (flow_flat), NOT the silent default the raw Dict::get
        // swallow answered.
        let v = crate::methods::dict_get_terminal(d, k, dv).map_err(|f| flow_flat(&f))?;
        interp.exit_call();
        Ok(v)
    }));
    // gh #196 Stage B-prime sibling: the WIDENED fused d.get host body —
    // the RAW i64 key register's probe (h_dict_get_bit_t's callee). The
    // exact §3.1 sequence the spec pins: inline identity hash (the body
    // set_host_dict_get_i64 already runs for Subscript) → key reify ONCE
    // (from_i64 canonicalizes) → probe_cache_get_hashed (the SAME #172-
    // safe reader the subscript seam uses; NOT the d.get→hash_of→
    // get_hashed path). Misses are served IN-PATH (get semantics):
    // no-default → bit 0; default-present → the slot value VERBATIM
    // (identity-preserving handle clone), bit = default is not None.
    // Hits write the value through; a None value answers bit 0 exactly
    // like the miss (the unit repr's discriminant check is the exact
    // a_ptr_eq). No enter_call/exit_call pair: an int key cannot dispatch
    // user __hash__, so no user code can run inside the probe (the
    // recursion-accounting parity the boxed seam keeps is unobservable
    // here by construction). APX_NO_RAW_GET=1 skips ONLY this install —
    // the boxed twin (h_dict_get / h_dict_get_isnone_t) keeps serving,
    // leaving a guaranteed-boxed-but-otherwise-identical binary.
    if std::env::var("APX_NO_RAW_GET").as_deref() != Ok("1") {
        ap_codegen_native::runtime::set_host_dict_get_bit(Some(
            |o, key, dv_slot, has_dv, dst_slot, ctx| {
                let ap_obj::value::Value::Dict(d) = o else {
                    // Non-dict receiver: sentinel → twin → composed fallback
                    // (the real .get may be user code — os.environ etc.).
                    return Err(());
                };
                // hash_i64 inline fast case: |x| < 2^61-1 the Python hash of
                // an int is the identity (−1 → −2) — no Int reify needed.
                // gh #358 W1: whole-domain hash_i64 (the exact hash_int
                // terminal for any i64-magnitude int — replaces the
                // Big-reify + ops::hash round-trip beyond the band).
                let h = ap_obj::hash::hash_i64(key) as u64;
                // gh #358 W1 (F-B): raw i64 terminal for the Big band
                // (same tri-state posture as the subscript seam: hit =
                // stored value verbatim; definitive miss = serve the
                // default IN-PATH exactly like the boxed miss below;
                // abstain = fall through unchanged to the boxed ladder).
                // PC stage 1 (unboxed dict lane): the probe is the
                // UNBOXED terminal — the hit answer is (raw, boxed)
                // in one return (the handle cloned under the state
                // guard), no Result<Value,String> marshalling; the bit
                // derives from the raw payload's VALUE CLASS (None
                // never hits — the terminal abstains on non-Int
                // values — so a Hit is always a real not-None value
                // → bit 1).
                if key < ap_obj::int::SMI_MIN || key > ap_obj::int::SMI_MAX {
                    match d.get_i64_raw_unboxed(key, h) {
                        RawI64Get::Hit(_raw, v) => {
                            ctx.slots[dst_slot as usize] = v;
                            return Ok(1);
                        }
                        RawI64Get::Miss => {
                            // get miss: the default in-path (bit
                            // semantics identical to the boxed miss
                            // arm below).
                            if has_dv != 0 {
                                let dv = ctx.slots[dv_slot as usize].clone();
                                let bit = if matches!(dv, ap_obj::value::Value::None) {
                                    0
                                } else {
                                    1
                                };
                                ctx.slots[dst_slot as usize] = dv;
                                return Ok(bit);
                            } else {
                                ctx.slots[dst_slot as usize] = ap_obj::value::Value::None;
                                return Ok(0);
                            }
                        }
                        RawI64Get::Abstain => {}
                    }
                }
                let kv = ap_obj::value::Value::Int(ap_obj::Int::from_i64(key));
                // gh #196 getseam (spec open question 1, resolved): the
                // MONO-key probe cache serves 0% on the distinct-key bench
                // shapes (one TLS row, 32k distinct keys → every access
                // falls to the locked get_hashed). The Stage C2 MULTI-KEY
                // table (mk_probe_get_hashed — the exact reader the boxed
                // subscript seam runs first at jit_hook's subscript body)
                // is the lock-free terminal for this shape: a raw-smi answer
                // is never None, so a served hit is bit 1 + write-through.
                // Not-admitted / miss / non-smi value → the mono cache and
                // then the locked probe below own it (exact: a None-valued
                // key answers bit 0 through probe_cache_get_hashed — mk only
                // ever commits smi-valued rows).
                if probe_cache_enabled() {
                    if let Some(smi_v) = d.mk_probe_get_hashed(&kv, h) {
                        ctx.slots[dst_slot as usize] =
                            ap_obj::value::Value::Int(ap_obj::Int::Smi(smi_v));
                        return Ok(1);
                    }
                }
                match d.probe_cache_get_hashed(&kv, h) {
                    Some(v) => {
                        // Hit: bit 0 only for the None singleton VALUE (a
                        // stored None is NOT a miss — {5: None}.get(5) is None).
                        let bit = if matches!(v, ap_obj::value::Value::None) {
                            0
                        } else {
                            1
                        };
                        ctx.slots[dst_slot as usize] = v;
                        Ok(bit)
                    }
                    None => {
                        // Miss: serve the default IN-PATH (a get miss is not
                        // exceptional; KeyError does not exist for get).
                        if has_dv != 0 {
                            let dv = ctx.slots[dv_slot as usize].clone();
                            let bit = if matches!(dv, ap_obj::value::Value::None) {
                                0
                            } else {
                                1
                            };
                            ctx.slots[dst_slot as usize] = dv;
                            Ok(bit)
                        } else {
                            ctx.slots[dst_slot as usize] = ap_obj::value::Value::None;
                            Ok(0)
                        }
                    }
                }
            },
        ));
        // PC stage 3 leaf 03-b: the BARE-get VALUE body (h_dict_get_val_t's
        // callee). The raw i64 terminal ONLY: hit with an i64-magnitude
        // int value → Ok(raw) + write-through the stored boxed handle;
        // every miss/None/non-int value → Err(()) → the caller's sentinel
        // → the twin (get semantics: None/default are legal answers the
        // unboxed register cannot carry — the twin recomputes the block
        // boxed-exact and the value flows). The probe rides the same
        // get_i64_raw_unboxed terminal the subscript seam uses (the #176
        // identity band + the whole-domain hash_i64 fallback inside).
        ap_codegen_native::runtime::set_host_dict_get_val(Some(|o, key, dst_slot, ctx| {
            let ap_obj::value::Value::Dict(d) = o else {
                return Err(());
            };
            let h = ap_obj::hash::hash_i64(key) as u64;
            match d.get_i64_raw_unboxed(key, h) {
                ap_obj::dict::RawI64Get::Hit(raw, boxed) => {
                    ctx.slots[dst_slot as usize] = boxed;
                    Ok(raw)
                }
                // Miss (get: None is the legal answer — twin serves it
                // boxed) / abstain (undecidable entry class, #172/#175 —
                // twin owns the exact verdict).
                _ => Err(()),
            }
        }));
    }
    // P09 tier-1 Stage B: the GUARDED smi-key dict read/write (the typed
    // region's dict-subscript members). Both bodies run the #172-safe
    // probe (probe_safe + guard-released replay inside PyDict) and defer
    // every miss/unhashable/tag-flip to the twin via the sentinel — the
    // fast path never raises, so the exact KeyError/TypeError rendering
    // comes from the twin's h_subscript / h_set_subscript arms.
    // Stage B' (gh #196): the READ seam serves the FULL i64 key domain
    // (the widened h_subscript_dict_t no longer gates the key to the smi
    // range; the hash-identity fast case + ops::hash fallback below hash
    // ANY i64 key exactly). APX_NO_RAW_GETITEM=1 skips this install per
    // the APX_NO_RAW_ITER precedent (A/B bench lever + a guaranteed-boxed
    // differential mode): the typed seam reads the unwired DICT_GET_I64_FN
    // → every subscript sentinels → the twin serves them boxed (the
    // pre-Stage-B' binary; [TIER1-SUBSCRIPT-STEPS] stays flat).
    if std::env::var("APX_NO_RAW_GETITEM").as_deref() != Ok("1") {
        ap_codegen_native::runtime::set_host_dict_get_i64(Some(|o, key| {
            let ap_obj::value::Value::Dict(d) = o else {
                return Err("TypeError: dict-get-i64 seam got non-dict".to_string());
            };
            // hash_i64 inline fast case: for |x| < 2^61-1 the Python hash of
            // an int is the identity (except -1 -> -2) — the exact hash the
            // tree-walker's py_hash would produce, no Int reify needed.
            // gh #358 W1: the whole i64 domain routes through hash_i64 —
            // beyond the identity band it IS the exact hash_int terminal
            // for any i64-magnitude int (`unsigned_abs % (2^61-1)`, sign,
            // -1 remap; the Big-magnitude path below SMI is the same
            // modulus math), which replaces the old `Int::from_i64` Big
            // ALLOCATION + ops::hash round-trip for the p09 2^62 keys.
            let h = ap_obj::hash::hash_i64(key) as u64;
            // gh #358 W1 (F-B): the RAW i64 terminal — the exact probe
            // over the raw register, NO key reify. The p09 getitem
            // shape's keys are i64-magnitude `Int::Big`s (mod 2^62 >
            // SMI_MAX=2^59): the old body paid `Int::from_i64(key)` — a
            // heap Big ALLOCATION per access — then the generic boxed
            // reader re-derived the same verdict. The mono/mk ladder
            // CANNOT serve that domain (both admit Smi/Str only), so the
            // Big band routes straight to the raw terminal; the Smi band
            // keeps the boxed ladder FIRST (the Stage C lock-free
            // terminal's design-target shape — one dict, one hot smi
            // key — must not regress behind a per-access lock).
            // Abstain (Bool/Float/Obj entry, contended acquire, kill-
            // switch off) => fall through UNCHANGED to the exact boxed
            // path (#172/#175 machinery owns the verdict, pre-W1
            // behavior verbatim). A definitive miss returns the same
            // sentinel the boxed miss returns (the twin raises the
            // exact KeyError text; the seam never renders it).
            //
            // PC stage 1 (unboxed dict lane): the probe is the UNBOXED
            // terminal (`get_i64_raw_unboxed`) — the hit answer comes
            // back as the raw payload + the write-through handle (the
            // handle cloned under the state guard, the raw arm's fence
            // posture), so the closure's per-access cost drops the boxed
            // Result<Value,String> marshalling and the receiver's
            // Value::Dict re-mint on the claimed shape. Miss/abstain
            // replay the EXACT boxed ladder below (verdicts identical).
            if key < ap_obj::int::SMI_MIN || key > ap_obj::int::SMI_MAX {
                match d.get_i64_raw_unboxed(key, h) {
                    RawI64Get::Hit(_raw, v) => return Ok(v),
                    RawI64Get::Miss => return Err("KeyError: (miss)".to_string()),
                    RawI64Get::Abstain => {}
                }
            }
            let kv = ap_obj::value::Value::Int(ap_obj::Int::from_i64(key));
            match d.probe_cache_get_hashed(&kv, h) {
                Some(v) => Ok(v),
                None => Err("KeyError: (miss)".to_string()),
            }
        }));
    }
    // gh #268 wall 1: the WRITE seam install — same hash discipline as the
    // read above (identity band |x| < 2^61-1 with −1→−2, ops::hash
    // fallback), full i64 key domain (Stage B' symmetry; the runtime.rs
    // smi range gate came off). APX_NO_RAW_SETITEM=1 skips this install
    // per the APX_NO_RAW_GETITEM precedent (A/B bench lever + a
    // guaranteed-boxed differential mode): the typed seam reads the
    // unwired DICT_SET_I64_FN → every store sentinels → the twin serves
    // them boxed (the pre-widening binary; [TIER1-SET-SUBSCRIPT-STEPS]
    // stays flat). The #172-respecting set path: PyDict::set_hashed runs
    // find_or_claim_safe under the state guard and ABSTAINS to its own
    // replay when a blocking eq pair is probed — this closure holds NO
    // other lock.
    if std::env::var("APX_NO_RAW_SETITEM").as_deref() != Ok("1") {
        ap_codegen_native::runtime::set_host_dict_set_i64(Some(|o, key, v| {
            let ap_obj::value::Value::Dict(d) = o else {
                return Err("TypeError: dict-set-i64 seam got non-dict".to_string());
            };
            let h = if key > -(0x1fff_ffff_ffff_ffff) && key < 0x1fff_ffff_ffff_ffff {
                (if key == -1 { -2 } else { key }) as u64
            } else {
                match ap_obj::ops::hash(&ap_obj::value::Value::Int(ap_obj::Int::from_i64(key))) {
                    Ok(x) => x as u64,
                    Err(_) => return Err("TypeError: unhashable".to_string()),
                }
            };
            let kv = ap_obj::value::Value::Int(ap_obj::Int::from_i64(key));
            d.set_hashed(kv, v.clone(), h);
            Ok(())
        }));
    }
    // PC stage 2 sub-c: the unboxed smi-row probe surface (the typed
    // region's INLINE first-probe member). The row only ever exists when
    // the dict smi terminal is on (the row producers all ride the
    // smi_terminal_enabled gate), so the kill-switch story is structural:
    // an off-switch process never installs rows and the seam abstains on
    // every call — the pre-stage-2 lane verbatim. APX_NO_RAW_GETITEM=1
    // (the Stage-B' A/B lever) skips THIS install too: the seam reads the
    // unwired pointer, abstains per access, and the full seam serves
    // everything (the counter-parity contract stays one-claim-per-access,
    // now owned entirely by the full seam).
    if std::env::var("APX_NO_RAW_GETITEM").as_deref() != Ok("1") {
        ap_codegen_native::runtime::set_host_smirow_probe(Some(std::sync::Arc::new(
            ap_codegen_native::runtime::SmiRowProbe {
                // The probe proper (row validation, kill-switch included);
                // the identity-band guard lives in the helper over dict.rs's
                // own smi_row_stamp_key (one definition — see dict.rs).
                probe: |d, key| ap_obj::dict::smi_row_probe_pub(d, key),
            },
        )));
    }
    // pp2-tier1 (s023 finding): the FULL compare protocol seam — the
    // JIT'd h_compare routes ordering ops through compare_values_pub
    // (user_compare → __lt__/__gt__ dunders), fixing the silent
    // "TypeError: '<' not supported between 'object' and 'object'"
    // divergence for user-class / IntEnum operands inside JIT'd bodies.
    ap_codegen_native::runtime::set_compare_full_fn(Some(|a, op, b| {
        let cop = match op {
            ap_codegen_native::runtime::CMP_LT => ap_ir::expr::CmpOp::Lt,
            ap_codegen_native::runtime::CMP_LTE => ap_ir::expr::CmpOp::LtE,
            ap_codegen_native::runtime::CMP_GT => ap_ir::expr::CmpOp::Gt,
            ap_codegen_native::runtime::CMP_GTE => ap_ir::expr::CmpOp::GtE,
            _ => return Err("TypeError: unknown JIT compare op".to_string()),
        };
        let interp = crate::interp::current_interp_for_bindings_pub();
        match crate::interp::compare_values_pub(&interp, a, cop, b) {
            Ok(v) => Ok(v),
            Err(crate::Flow::Raise(ev)) => {
                let class = intern_class(&ev.class);
                let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
                Err(format!(
                    "{}: {}",
                    ev.class,
                    probe.py_str().unwrap_or_default()
                ))
            }
            Err(_) => Err("SystemError: non-raise Flow in JIT compare".to_string()),
        }
    }));
    // 02.05f: the boxed OSR registry seam — the tier-0 back-edge poll
    // probes THIS function (installed once per process; the lookup is
    // pure over the registry + the JIT cache, no interpreter state).
    ap_codegen_native::runtime::set_host_osr_poll(osr_registry_lookup);
    // gh #415 (fix/415-reosr-dict): the transfer recorder — h_osr_poll
    // calls it on every non-NULL poll answer so osr_registry_lookup's
    // re-OSR gate can refuse the SECOND transfer of the same (fn_key,
    // header) (the leaf-19 re-OSR Class-S break; see OSR_TRANSFERRED).
    ap_codegen_native::runtime::set_host_osr_transferred(Some(|fn_key, header| {
        OSR_TRANSFERRED.with(|s| {
            s.borrow_mut().insert((fn_key, header));
        });
    }));
    // hp-forloop: the iterator-protocol seams (S-02-17). The JIT'd
    // for-loop desugaring lowers `for x in it:` to iter() once + next()
    // per step through these pointers. The host side routes through the
    // EXACT tree-walker surfaces:
    // - iter:  interp::iterable_of_public (PyIterator::of over the
    //   runtime iterator table — list/tuple/str/range/dict/generator
    //   unified) + register_shared_iter_pub (live-table handle with a
    //   gen_id, the same shape builtin_iter hands back; needed because
    //   next() and iter() re-entry resolve the handle by gen_id).
    // - next:  resolve the handle's registered id by gen_id, then
    //   pull_iter_pub — the generator-aware pull (odd ids route through
    //   gen_pull; StopIteration answers None → the loop's exit edge).
    //   UserInstance __iter__/__next__ protocol objects resolve through
    //   builtin_iter/builtin_next surfaces on the build side (iterable_of
    //   handles containers; special_lookup objects go via the same
    //   register_iter path the tree-walker's Stmt::For uses — exposed
    //   below as register_iter_pub).
    ap_codegen_native::runtime::set_iter_new_fn(Some(|o| {
        let interp = crate::interp::current_interp_for_bindings_pub();
        // register_iter_pub is the tree-walker's Stmt::For entry point:
        // it handles Iterator/Generator handles (re-uses their id),
        // UserInstance __iter__ (generator-function interception), and
        // the generic iterable_of path — so JIT'd loops iterate exactly
        // what tier-0 loops iterate.
        let id = match crate::interp::register_iter_pub(&interp, o) {
            Ok(id) => id,
            Err(crate::Flow::Raise(ev)) => {
                let class = intern_class(&ev.class);
                let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
                return Err(format!(
                    "{}: {}",
                    ev.class,
                    probe.py_str().unwrap_or_default()
                ));
            }
            Err(_) => return Err("SystemError: non-raise Flow in JIT iter".to_string()),
        };
        let obj = ap_obj::PyObject::new(ap_obj::ObjKind::Iterator, "iterator");
        *obj.gen_id.lock().unwrap_or_else(|p| p.into_inner()) = Some(id);
        Ok(ap_obj::value::Value::Obj(obj))
    }));
    ap_codegen_native::runtime::set_iter_next_fn(Some(|h| {
        let Some(id) = (match h {
            ap_obj::value::Value::Obj(o) => *o.gen_id.lock().unwrap_or_else(|p| p.into_inner()),
            _ => None,
        }) else {
            return Err("TypeError: 'NoneType' object is not an iterator".to_string());
        };
        let interp = crate::interp::current_interp_for_bindings_pub();
        match crate::interp::pull_iter_pub(&interp, id) {
            Ok(Some(v)) => Ok(Some(v)),
            Ok(None) => Ok(None), // StopIteration → the loop's exit edge
            Err(crate::Flow::Raise(ev)) => Err(format!("{}: {}", ev.class, {
                let class = intern_class(&ev.class);
                let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
                probe.py_str().unwrap_or_default()
            })),
            Err(_) => Err("SystemError: non-raise Flow in JIT iter-next".to_string()),
        }
    }));
    // D7 (raw-smi dict-cursor pull): the RAW seam h_iter_next_t tries
    // FIRST. Same per-element answer domain as the boxed stepper (raw smi
    // / exhausted / exception / "not mine"), but the claimed shape — a
    // live DictCursor iterator over a dict — pulls through
    // dict.next_key_raw: the key comes out as a raw i64 classification,
    // with NO iterator-table lookup, NO handle clone, and NO pull_iter
    // bookkeeping per element. Any deviation (odd id = generator,
    // non-cursor state, non-smi key) answers RawSmiStep::Boxed and the
    // unchanged boxed body below keeps every protocol behavior.
    // APX_NO_RAW_ITER=1 skips the install (A/B bench lever + a
    // guaranteed-boxed differential mode; the boxed path alone is the
    // pre-D7 binary).
    if std::env::var("APX_NO_RAW_ITER").as_deref() != Ok("1") {
        ap_codegen_native::runtime::set_iter_next_smi_fn(Some(iter_next_smi_pull));
    }
    // PERF-R3 Lane 1 (AOT raw-list cursor): the claim seam — resolve a
    // registered iterator id to its live SharedList container. Same shape
    // discipline as iter_next_smi_pull's capture arm (even id, SharedList
    // state); the claim answers the Gc pointer as a raw address. The
    // ITERATOR TABLE keeps the entry alive for the claim's lifetime
    // contract (the emitter admission forbids any in-body writer of the
    // `it` temp — no Drop can fire mid-loop; the F5 dead-id prune cannot
    // take the iterator out from under a live loop). Unwired otherwise
    // (fail-closed; APX_NO_RAW_ITER=1 keeps it unwired for the A/B).
    if std::env::var("APX_NO_RAWITER").as_deref() != Ok("1") {
        ap_codegen_native::runtime::set_list_cursor_claim_fn(Some(list_cursor_claim));
    }
}

/// PERF-R3 Lane 1: the AOT raw-list-cursor claim — the SharedList arm of
/// the D7 capture walk, narrowed to the raw pointer answer. Even id only
/// (generators boxed); the claim is position-independent (no cursor
/// capture — the raw loop owns its own cursor home).
pub fn list_cursor_claim(id: u64) -> Option<u64> {
    if id % 2 != 0 {
        return None;
    }
    let interp = crate::interp::current_interp_for_bindings_pub();
    let its = interp.iterators.lock().unwrap_or_else(|p| p.into_inner());
    let it = its.get(&id)?;
    let st = it.state.lock().unwrap_or_else(|p| p.into_inner());
    match &*st {
        crate::iter::IterState::SharedList(l, _) => Some(ap_obj::value::addr_of(l) as u64),
        _ => None,
    }
}

/// D7: per-iterator cache entry for the raw dict-cursor pull. Holds the
/// SAME Arc<PyIterator> handle the registered table holds (so interleaved
/// user next() pulls observe the shared cursor state — CPython's
/// di_used-sharing semantics), plus the dict-address fingerprint that
/// pins the cached handle to its DictCursor dict. gh #196: `values`
/// records WHICH raw column the claim was captured on (false = keys /
/// next_key_raw, true = values / next_value_raw) — a claim only
/// survives while the state stays in that exact arm; the other arm
/// invalidates (boxed owns it).
/// gh #268 wall 4: `arm` generalizes the flag to a discriminant over the
/// whole claimed-shape set (dict-keys / dict-values / list / tuple /
/// range / set). The hit path re-verifies state-shape == claimed arm on
/// EVERY pull exactly as the bool flag did; any mismatch invalidates
/// (boxed owns the iterator). The address fingerprints are the container
/// the claim was captured on (the list/tuple/set/range object's Arc).
struct SmiCursorCacheEntry {
    id: u64,
    addr: usize,
    it: Arc<crate::iter::PyIterator>,
    /// gh #196: the captured claim's column (keys vs values) — the dict
    /// families' two-value view of [`RawArm`].
    values: bool,
    /// gh #268 wall 4: the captured claim's arm discriminant. Kept
    /// alongside `values` (dict arms still select on the bool) so the
    /// dict hit-path code is untouched; the new families match on `arm`.
    arm: RawArm,
}

/// gh #268 wall 4: the claimed-arm discriminant (see
/// [`SmiCursorCacheEntry`]). DictKeys/DictValues preserve the D7/gh#196
/// two-arm story; List/Tuple/Range/Set are the wall-4 families.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RawArm {
    DictKeys,
    DictValues,
    List,
    Tuple,
    Range,
    Set,
}

thread_local! {
    /// One-entry cache: the typed-loop shape is a single hot dict loop at
    /// a time. Keyed by the registered table id; the dict-address
    /// fingerprint + the state-shape probe re-verified on EVERY hit keep
    /// a stale entry impossible (a state swap invalidates instead of
    /// answering). The cached Arc keeps the iterator alive, so the F5
    /// dead-id prune can never fire mid-loop (no Drop → no dead id) —
    /// the table entry outlives the loop exactly as the boxed path's
    /// does between pulls.
    static SMI_CURSOR: RefCell<Option<SmiCursorCacheEntry>> = const { RefCell::new(None) };
}

/// D7: the RuntimeError text — byte-identical to the boxed pull sites'
/// conversion (interp.rs pull_iter_inner / the dict_cursor pins).
const DICT_MUTATED_MSG: &str = "RuntimeError: dictionary changed size during iteration";

// gh #428: the tier-1 raise-chaining converter installs exactly once per
// process (init_tier is called once per run; the flag makes a re-init
// harmless rather than double-swapping the seam).
thread_local! {
    static INFLIGHT_CHAIN_INSTALLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// D7: the raw seam body — classify one pull for h_iter_next_t's raw
/// first-try. Claimed shape: an EVEN table id (odd = generator, boxed no
/// matter what) whose iterator state is a DictCursor. The FIRST raw pull
/// per loop runs the miss path (table probe + capture); subsequent pulls
/// run the hit path — one state-Mutex lock on the cached handle, the raw
/// pull, no table traffic.
fn iter_next_smi_pull(h: &Value) -> ap_codegen_native::runtime::RawSmiStep {
    use ap_codegen_native::runtime::RawSmiStep;
    // Resolve the registered iterator id (same shape the boxed closure
    // uses). Odd ids are generators — boxed, no question.
    let Some(id) = (match h {
        Value::Obj(o) => *o.gen_id.lock().unwrap_or_else(|p| p.into_inner()),
        _ => None,
    }) else {
        return RawSmiStep::Boxed;
    };
    if id % 2 != 0 {
        return RawSmiStep::Boxed;
    }
    // ---- hit path: pull through the cached handle's SHARED state ----
    // Ok(None) = cache didn't match this id (-> miss path below);
    // Ok(Some(step)) = the pull ran, hand the step up; Err(()) = the
    // state swapped away from the claimed cursor arm (cache
    // invalidated, this pull goes boxed). gh #196: the cache entry's
    // `values` flag selects the claimed arm — a keys claim pulls
    // through DictCursor/next_key_raw, a values claim through
    // DictValuesCursor/next_value_raw; the OTHER arm invalidates
    // (the boxed path owns that iterator, byte-identical fallback).
    // gh #268 wall 4: the four non-dict family arms join the same
    // protocol (see `next_nondict_raw` for the pull contract and the
    // per-pull refusal rules).
    enum RawPull {
        Keys(Result<Option<i64>, ap_obj::dict::RawKeyPull>),
        Values(Result<Option<i64>, ap_obj::dict::RawValuePull>),
        NonDict(crate::iter::RawNondictPull),
    }
    let hit: Result<Option<RawPull>, ()> = SMI_CURSOR.with(|c| {
        let mut slot = c.borrow_mut();
        let Some(e) = slot.as_ref() else {
            return Ok(None);
        };
        if e.id != id {
            return Ok(None);
        }
        let mut st = e.it.state.lock().unwrap_or_else(|p| p.into_inner());
        match (&mut *st, e.values, e.arm) {
            (crate::iter::IterState::DictCursor(d, cur), false, RawArm::DictKeys) => {
                // LIVE and still our dict: pull through the shared
                // cursor IN PLACE (the cursor lives in the shared
                // state — interleaved user next() pulls and the
                // sticky-poison/disarm flags all stay exactly the
                // boxed path's shared-state story).
                Ok(Some(RawPull::Keys(d.next_key_raw(cur))))
            }
            (crate::iter::IterState::DictValuesCursor(d, cur), true, RawArm::DictValues) => {
                // gh #196: the values claim — same shared-cursor
                // story, over the entry VALUE column.
                Ok(Some(RawPull::Values(d.next_value_raw(cur))))
            }
            (crate::iter::IterState::SharedList(l, cur), _, RawArm::List) => {
                // gh #268 wall 4: the list claim — reads the SHARED
                // container in place (Fix-C semantics: current
                // contents exactly like the boxed arm).
                Ok(Some(RawPull::NonDict(crate::iter::next_list_raw(l, cur))))
            }
            (crate::iter::IterState::SharedTuple(t, cur), _, RawArm::Tuple) => {
                Ok(Some(RawPull::NonDict(crate::iter::next_tuple_raw(t, cur))))
            }
            (crate::iter::IterState::Range { .. }, _, RawArm::Range) => {
                // The T121 lock-free cursor is the LIVE range cursor
                // (next() answers from it, not the state Mutex copy).
                // The raw pull rides the same atomic so interleaved
                // boxed pulls and raw pulls share one cursor.
                let it2 = e.it.clone();
                drop(st);
                Ok(Some(RawPull::NonDict(it2.next_range_raw())))
            }
            (crate::iter::IterState::SetCursor(s, elems, cur), _, RawArm::Set) => Ok(Some(
                RawPull::NonDict(crate::iter::next_set_raw(s, elems, cur)),
            )),
            _ => {
                // State swapped away from the claimed arm: invalidate —
                // the boxed path owns this iterator now.
                drop(st);
                *slot = None;
                Err(())
            }
        }
    });
    match hit {
        Err(()) => return RawSmiStep::Boxed,
        Ok(None) => {} // miss -> capture below
        Ok(Some(RawPull::NonDict(r))) => {
            // gh #268 wall 4: the family pull answer — one protocol for
            // all four families. Refused (NonSmiElement, the lazy
            // i64::MIN / non-Smi / non-positive gate) invalidates the
            // cache WITHOUT advancing the cursor (the boxed pull takes
            // exactly that element — the NonSmiKey precedent); Ok(None)
            // is clean exhaustion (already disarmed for set/tuple-style
            // state where a disarm exists; list/range have no Mutated
            // channel — stable views, pinned invariant).
            return match r {
                crate::iter::RawNondictPull::Yield(k) => match k {
                    crate::iter::RawYield::List(v) => RawSmiStep::SmiList(v),
                    crate::iter::RawYield::Tuple(v) => RawSmiStep::SmiTuple(v),
                    crate::iter::RawYield::Range(v) => RawSmiStep::SmiRange(v),
                    crate::iter::RawYield::Set(v) => RawSmiStep::SmiSet(v),
                },
                crate::iter::RawNondictPull::Exhausted => RawSmiStep::Exhausted,
                crate::iter::RawNondictPull::NonSmiElement => {
                    SMI_CURSOR.with(|c| *c.borrow_mut() = None);
                    RawSmiStep::Boxed
                }
            };
        }
        Ok(Some(RawPull::Keys(r))) => {
            return match r {
                Ok(Some(k)) => RawSmiStep::Smi(k),
                Ok(None) => {
                    // Exhausted: the disarm ran inside next_key_raw and
                    // the cursor is disarmed in the SHARED state, so any
                    // later re-pull (user-held iterator) answers Ok(None)
                    // from the disarmed cursor exactly as the boxed path
                    // would. The table entry outlives the loop (the
                    // cached Arc holds it); the dead-id prune at Drop
                    // sees the same state the boxed path leaves.
                    RawSmiStep::Exhausted
                }
                Err(ap_obj::dict::RawKeyPull::Mutated) => {
                    // Sticky-poison written back into the shared cursor;
                    // park the marker cell (the same cell every boxed
                    // pull site converts) so any later pull re-raises
                    // through the boxed channel too. Answer the exception
                    // with the exact boxed-path text.
                    SMI_CURSOR.with(|c| {
                        if let Some(e) = c.borrow().as_ref() {
                            e.it.dict_error.set(true);
                        }
                    });
                    RawSmiStep::Exc(DICT_MUTATED_MSG.to_string())
                }
                Err(ap_obj::dict::RawKeyPull::NonSmiKey) => {
                    // First non-smi key reached: invalidate the cache — a
                    // mixed dict never re-enters the raw claim. The
                    // cursor is parked ON the entry (next_key_raw did not
                    // advance it); the boxed pull takes exactly it.
                    SMI_CURSOR.with(|c| *c.borrow_mut() = None);
                    RawSmiStep::Boxed
                }
            };
        }
        Ok(Some(RawPull::Values(r))) => {
            return match r {
                Ok(Some(v)) => {
                    // gh #196: the A/B answer for the values path — the
                    // SmiVal variant advances TIER1_RAW_VAL_STEPS (not the
                    // keys counter) while TIER1_ELEM_STEPS advances for
                    // either column.
                    RawSmiStep::SmiVal(v)
                }
                Ok(None) => {
                    // Exhausted: disarmed in the SHARED state (same
                    // keys-path contract).
                    RawSmiStep::Exhausted
                }
                Err(ap_obj::dict::RawValuePull::Mutated) => {
                    // Sticky-poison written back; park the marker cell
                    // + exact boxed-path text (same conversion as keys).
                    SMI_CURSOR.with(|c| {
                        if let Some(e) = c.borrow().as_ref() {
                            e.it.dict_error.set(true);
                        }
                    });
                    RawSmiStep::Exc(DICT_MUTATED_MSG.to_string())
                }
                Err(ap_obj::dict::RawValuePull::NonSmiValue) => {
                    // First non-smi value reached: invalidate — the
                    // cursor is parked ON the entry (next_value_raw did
                    // not advance it); the boxed pull takes exactly it.
                    SMI_CURSOR.with(|c| *c.borrow_mut() = None);
                    RawSmiStep::Boxed
                }
            };
        }
    }
    // ---- miss path: probe + capture, one raw pull ----
    // gh #196: EITHER cursor arm is claimable; the captured column
    // rides the cache entry (the hit path re-verifies the exact arm).
    // gh #268 wall 4: the four non-dict families join (see the Capture
    // arms for the per-family claim gates).
    enum Capture {
        Keys(
            Arc<crate::iter::PyIterator>,
            Arc<ap_obj::dict::PyDict>,
            ap_obj::dict::DictCursor,
        ),
        Values(
            Arc<crate::iter::PyIterator>,
            Arc<ap_obj::dict::PyDict>,
            ap_obj::dict::DictCursor,
        ),
        List(
            Arc<crate::iter::PyIterator>,
            ap_obj::Gc<ap_obj::value::PyList>,
            usize,
        ),
        Tuple(
            Arc<crate::iter::PyIterator>,
            ap_obj::Gc<ap_obj::value::Tuple>,
            usize,
        ),
        Range(Arc<crate::iter::PyIterator>),
        Set(
            Arc<crate::iter::PyIterator>,
            ap_obj::Gc<ap_obj::dict::PySet>,
        ),
    }
    // OQ-1 / wall-4 claim gates, applied at CAPTURE time:
    //   * range — the yield domain is the arithmetic window; if the
    //     window can produce a non-encodable yield (any bound outside
    //     the positive-smi band: i64::MIN collision per OQ-1 AND the
    //     >= 2^60 status-bit collision — one invariant, "every raw yield
    //     survives the emitter's return-channel classification"), the
    //     claim is REFUSED for the whole iterator (byte-exact Boxed).
    //     A live in-band window can still go out of band mid-loop? No:
    //     stop/step are immutable after construction (iter.rs Range
    //     contract), so the window check is exhaustive.
    //   * list/tuple/set — lazy per-pull check inside the pull fns
    //     (element not a positive smi, including i64::MIN, refuses that
    //     pull; the cursor is parked ON the element, cache cleared, the
    //     boxed pull takes exactly it — NonSmiKey precedent).
    fn range_window_raw_encodable(cur: i64, stop: i64, step: i64) -> bool {
        // Every value the loop can deliver must be a positive smi
        // (1..=SMI_MAX): negatives collide with the emitter's sign-bit
        // slow-classification channel, zero would be a legal-but-
        // non-positive yield (kept boxed for one uniform per-family
        // rule), > SMI_MAX collides with the status bits. The FIRST
        // delivered value is `cur` itself and the delivered domain is
        // {cur + k*step : cont-check passes}, so the extremes of the
        // walk are min(cur, last) .. max(cur, last) in the delivered
        // order. Computing the exact last element: floor-divide the
        // (stop - cur) span; overflow-proof via i128.
        if !(1..=ap_obj::int::SMI_MAX).contains(&cur) {
            return false;
        }
        if step == 0 {
            return false; // unreachable (range() rejects), defensive
        }
        // The largest magnitude the walk can DELIVER is bounded by the
        // largest in-window value; the window is [min, max] of
        // (cur, last-delivered). last = cur + k*step where k = the
        // largest integer with cont(last) true. For step > 0:
        // k = ceil((stop - cur) / step) - 1; step < 0 symmetric.
        let span = (stop as i128) - (cur as i128);
        let st = step as i128;
        let last = if st > 0 {
            // smallest v >= stop: cur + ceil(span/st)*st; last = that - st
            let q = span.div_euclid(st) + i128::from(span.rem_euclid(st) != 0);
            cur as i128 + (q - 1) * st
        } else {
            // smallest v <= stop: cur + ceil(span/st)*st (span <= 0, st < 0)
            let q = if span % st == 0 {
                span / st
            } else {
                span / st + 1
            };
            cur as i128 + (q - 1) * st
        };
        (1..=ap_obj::int::SMI_MAX as i128).contains(&last)
    }
    let interp = crate::interp::current_interp_for_bindings_pub();
    let capture: Option<Capture> = (|| {
        let its = interp.iterators.lock().unwrap_or_else(|p| p.into_inner());
        let it = its.get(&id)?;
        let st = it.state.lock().unwrap_or_else(|p| p.into_inner());
        match &*st {
            crate::iter::IterState::DictCursor(d, cur) => {
                Some(Capture::Keys(it.clone(), Arc::clone(d), *cur))
            }
            crate::iter::IterState::DictValuesCursor(d, cur) => {
                Some(Capture::Values(it.clone(), Arc::clone(d), *cur))
            }
            crate::iter::IterState::SharedList(l, cur) => {
                Some(Capture::List(it.clone(), l.clone(), *cur))
            }
            crate::iter::IterState::SharedTuple(t, cur) => {
                Some(Capture::Tuple(it.clone(), t.clone(), *cur))
            }
            crate::iter::IterState::Range {
                cur,
                stop,
                step,
                big,
            } => {
                // big is the DORMANT bigint escape hatch (zero writers);
                // a Some(big) window is unbounded i64-wise → refuse.
                if big.is_some() || !range_window_raw_encodable(*cur, *stop, *step) {
                    return None;
                }
                Some(Capture::Range(it.clone()))
            }
            crate::iter::IterState::SetCursor(s, _elems, _cur) => {
                // The snapshot rides the SHARED state (the boxed arm's
                // own snapshot slot) — captured lazily at first pull by
                // next_set_raw, byte-identical order/content.
                Some(Capture::Set(it.clone(), s.clone()))
            }
            _ => None,
        }
    })();
    match capture {
        None => return RawSmiStep::Boxed,
        Some(Capture::List(it, l, cur)) => {
            // gh #268 wall 4: the first family pull runs IN PLACE against
            // the SHARED state (one lock, cursor advanced inside it) —
            // the same shared-state story the dict captures keep. On a
            // yielded smi, claim (seed the cache); on refusal, the
            // cursor is already parked ON the element inside the state
            // (the boxed pull takes exactly it); on exhaustion at the
            // first pull, do NOT claim (byte-identical to the dict
            // exhaustion-first-pull contract: the boxed path re-runs
            // this pull + its bookkeeping).
            let mut cur = cur;
            let r = {
                let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                match &mut *st {
                    crate::iter::IterState::SharedList(_, back) => {
                        let r = crate::iter::next_list_raw(&l, back);
                        cur = *back;
                        r
                    }
                    _ => unreachable!("List capture against a swapped state"),
                }
            };
            match r {
                crate::iter::RawNondictPull::Yield(k) => {
                    let v = match k {
                        crate::iter::RawYield::List(v) => v,
                        _ => unreachable!("next_list_raw yields only RawYield::List"),
                    };
                    SMI_CURSOR.with(|c| {
                        *c.borrow_mut() = Some(SmiCursorCacheEntry {
                            id,
                            addr: ap_obj::value::addr_of(&l),
                            it,
                            values: false,
                            arm: RawArm::List,
                        });
                    });
                    RawSmiStep::SmiList(v)
                }
                crate::iter::RawNondictPull::Exhausted => RawSmiStep::Boxed,
                crate::iter::RawNondictPull::NonSmiElement => RawSmiStep::Boxed,
            }
        }
        Some(Capture::Keys(it, d, mut cur)) => {
            let r = d.next_key_raw(&mut cur);
            match r {
                Ok(Some(k)) => {
                    // Claim the shape: write the advanced cursor BACK to the
                    // shared state (the cache holds the handle, not a fork of
                    // the cursor), then seed the cache for the remaining pulls.
                    {
                        let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                        if let crate::iter::IterState::DictCursor(_, back) = &mut *st {
                            *back = cur;
                        }
                    }
                    let dict_addr = Arc::as_ptr(&d) as usize;
                    SMI_CURSOR.with(|c| {
                        *c.borrow_mut() = Some(SmiCursorCacheEntry {
                            id,
                            addr: dict_addr,
                            it,
                            values: false,
                            arm: RawArm::DictKeys,
                        });
                    });
                    RawSmiStep::Smi(k)
                }
                Ok(None) => {
                    // Exhausted AT THE FIRST RAW PULL (empty dict, or a loop the
                    // boxed path already ran to exhaustion before the raw seam
                    // first saw it). Do NOT claim: the cursor is untouched here
                    // (no write-back), so the boxed path re-runs this exact
                    // exhausted pull and its exhaustion bookkeeping (dead-id
                    // prune) runs once — byte-identical table state to a run
                    // with the raw seam unwired.
                    RawSmiStep::Boxed
                }
                Err(ap_obj::dict::RawKeyPull::Mutated) => {
                    // Mutated at the first raw pull: write the poisoned cursor
                    // back, park the marker cell, answer the exception (the
                    // boxed conversion would produce the identical state: sticky
                    // cursor + dict_error set + the exact RuntimeError text).
                    {
                        let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                        if let crate::iter::IterState::DictCursor(_, back) = &mut *st {
                            *back = cur;
                        }
                    }
                    it.dict_error.set(true);
                    RawSmiStep::Exc(DICT_MUTATED_MSG.to_string())
                }
                Err(ap_obj::dict::RawKeyPull::NonSmiKey) => {
                    // First live entry is not a smi (str-key dict): boxed from
                    // pull 1. Cursor parked on the entry (no advance, no
                    // write-back — the boxed pull takes it).
                    RawSmiStep::Boxed
                }
            }
        }
        Some(Capture::Values(it, d, mut cur)) => {
            // gh #196: the values first-pull mirror — byte-identical
            // claim/write-back/exc contract over next_value_raw.
            let r = d.next_value_raw(&mut cur);
            match r {
                Ok(Some(v)) => {
                    {
                        let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                        if let crate::iter::IterState::DictValuesCursor(_, back) = &mut *st {
                            *back = cur;
                        }
                    }
                    let dict_addr = Arc::as_ptr(&d) as usize;
                    SMI_CURSOR.with(|c| {
                        *c.borrow_mut() = Some(SmiCursorCacheEntry {
                            id,
                            addr: dict_addr,
                            it,
                            values: true,
                            arm: RawArm::DictValues,
                        });
                    });
                    RawSmiStep::SmiVal(v)
                }
                Ok(None) => {
                    // Exhausted at the first raw pull: do NOT claim (the
                    // boxed path re-runs this pull + its bookkeeping).
                    RawSmiStep::Boxed
                }
                Err(ap_obj::dict::RawValuePull::Mutated) => {
                    {
                        let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                        if let crate::iter::IterState::DictValuesCursor(_, back) = &mut *st {
                            *back = cur;
                        }
                    }
                    it.dict_error.set(true);
                    RawSmiStep::Exc(DICT_MUTATED_MSG.to_string())
                }
                Err(ap_obj::dict::RawValuePull::NonSmiValue) => {
                    // First live value is not a smi: boxed from pull 1,
                    // cursor parked on the entry.
                    RawSmiStep::Boxed
                }
            }
        }
        Some(Capture::Tuple(it, t, cur)) => {
            // gh #268 wall 4: the tuple first-pull mirror (immutable
            // container: no Mutated channel — pinned stable-view
            // invariant).
            let mut cur = cur;
            let r = {
                let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                match &mut *st {
                    crate::iter::IterState::SharedTuple(_, back) => {
                        let r = crate::iter::next_tuple_raw(&t, back);
                        cur = *back;
                        r
                    }
                    _ => unreachable!("Tuple capture against a swapped state"),
                }
            };
            match r {
                crate::iter::RawNondictPull::Yield(k) => {
                    let v = match k {
                        crate::iter::RawYield::Tuple(v) => v,
                        _ => unreachable!("next_tuple_raw yields only RawYield::Tuple"),
                    };
                    SMI_CURSOR.with(|c| {
                        *c.borrow_mut() = Some(SmiCursorCacheEntry {
                            id,
                            addr: ap_obj::value::addr_of(&t),
                            it,
                            values: false,
                            arm: RawArm::Tuple,
                        });
                    });
                    RawSmiStep::SmiTuple(v)
                }
                crate::iter::RawNondictPull::Exhausted => RawSmiStep::Boxed,
                crate::iter::RawNondictPull::NonSmiElement => RawSmiStep::Boxed,
            }
        }
        Some(Capture::Range(it)) => {
            // gh #268 wall 4: the range first pull through the SAME
            // lock-free cursor the boxed next() uses (the T121 atomic —
            // interleaved boxed/raw pulls share one cursor). The window
            // gate already ran at capture (exhaustive — stop/step
            // immutable), so the pull cannot refuse.
            let r = it.next_range_raw();
            match r {
                crate::iter::RawNondictPull::Yield(k) => {
                    let v = match k {
                        crate::iter::RawYield::Range(v) => v,
                        _ => unreachable!("next_range_raw yields only RawYield::Range"),
                    };
                    SMI_CURSOR.with(|c| {
                        *c.borrow_mut() = Some(SmiCursorCacheEntry {
                            id,
                            addr: ap_obj::value::addr_of(&it),
                            it,
                            values: false,
                            arm: RawArm::Range,
                        });
                    });
                    RawSmiStep::SmiRange(v)
                }
                // Range exhaustion through the raw seam STILL does not
                // claim (boxed re-runs the pull + its bookkeeping — the
                // same exhaustion-first-pull contract as dict).
                crate::iter::RawNondictPull::Exhausted => RawSmiStep::Boxed,
                crate::iter::RawNondictPull::NonSmiElement => {
                    unreachable!("in-band range windows never refuse")
                }
            }
        }
        Some(Capture::Set(it, s)) => {
            // gh #268 wall 4: the set first pull. The snapshot rides the
            // SHARED state's Option<Vec<Value>> slot — next_set_raw
            // populates it on first pull with the boxed arm's exact
            // elements_snapshot order/content, and the lazy-snapshot
            // window (issue #169) is shared by construction.
            let r = {
                let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                match &mut *st {
                    crate::iter::IterState::SetCursor(sh, elems, back) => {
                        crate::iter::next_set_raw(&s, elems, back)
                    }
                    _ => unreachable!("Set capture against a swapped state"),
                }
            };
            match r {
                crate::iter::RawNondictPull::Yield(k) => {
                    let v = match k {
                        crate::iter::RawYield::Set(v) => v,
                        _ => unreachable!("next_set_raw yields only RawYield::Set"),
                    };
                    SMI_CURSOR.with(|c| {
                        *c.borrow_mut() = Some(SmiCursorCacheEntry {
                            id,
                            addr: ap_obj::value::addr_of(&s),
                            it,
                            values: false,
                            arm: RawArm::Set,
                        });
                    });
                    RawSmiStep::SmiSet(v)
                }
                crate::iter::RawNondictPull::Exhausted => RawSmiStep::Boxed,
                crate::iter::RawNondictPull::NonSmiElement => RawSmiStep::Boxed,
            }
        }
    }
}

fn parse_tier(m: &str) -> Option<TierMode> {
    match m {
        "0" => Some(TierMode::Tree),
        "jit" | "adaptive" => Some(TierMode::Adaptive),
        // fast-path leaf 00-infra/02: the flat-bytecode dispatch tier.
        "bytecode" => Some(TierMode::Bytecode),
        // 02.06: the AoT binary's mode — the dispatch arm consults the
        // registered manifest FIRST (aot_runtime::entry_for), falling
        // back to this same adaptive/JIT route (the tree-walker twin is
        // the last resort). Gate parity: the tier flag must never let a
        // silent "no JIT" mode masquerade as AoT.
        "aot" => Some(TierMode::Adaptive),
        _ => None,
    }
}

pub fn tier_mode() -> TierMode {
    TIER_MODE.with(|t| t.get())
}

/// fp-rollout 03: install the per-function override table from
/// `APX_TIER_SEAM_OVERRIDE`, resolved against the freshly-built module
/// registry. Returns Err with every rejection reason; `exec_module` turns
/// that into a loud Python-visible error instead of a silent no-op. The
/// table is process-global and installed exactly once.
pub fn install_tier_seam_for_registry(registry: &crate::interp::FnRegistry) -> Result<(), String> {
    let Ok(spec) = std::env::var("APX_TIER_SEAM_OVERRIDE") else {
        return Ok(()); // no spec: one-mode-per-run default, all gates unchanged
    };
    if spec.trim().is_empty() {
        return Ok(());
    }
    let result = install_tier_seam(&spec, registry);
    if result.is_ok() {
        eprintln!(
            "[TIER-SEAM] installed {} per-function overrides: {}",
            TIER_SEAM_NAMES.get().map(Vec::len).unwrap_or(0),
            TIER_SEAM_NAMES
                .get()
                .map(|v| v
                    .iter()
                    .map(|(n, t, _)| format!("{n}={}", t.as_str()))
                    .collect::<Vec<_>>()
                    .join(","))
                .unwrap_or_default()
        );
    }
    result
}

// ===========================================================================
// 02.05f — the boxed OSR registry + dispatch arm.
//
// The OSR registry maps (fn_key, header) → entry pointer. The back-edge
// poll (compiled into tier-0 by clif.rs's OsrPoll arm) probes it through
// runtime::set_host_osr_poll's inverted seam (installed once in
// init_tier); on a hit, tier-0 builds the OsrTransferBuffer in a stack
// slot, calls the entry (OSR-BY-CALL — osr.rs), and abandons its frame.
//
// Compile routing: OSR entries are compiled through the SAME background
// driver (tierup::request_osr / poll_osr), keyed (fn_key, header), with
// the disable marker permanently blacklisting the header (failed-tier-up-
// disables). The eligible-header set is fixed per function at cache-insert
// time (osr::loop_headers — while-shape polls only; each resolved header
// passes the OSR_MAX_LIVE eligibility gate here, reported under
// APX_TIER_DEBUG when refused).
// ===========================================================================

thread_local! {
    /// (fn_key, header) → OSR-entry pointer (null = blacklisted: an
    /// ineligible live set or a failed compile — never retried).
    static OSR_ENTRIES: RefCell<HashMap<(u64, u32), *const u8>> =
        RefCell::new(HashMap::new());
    /// OSR compile requests in flight (or answered) — the exactly-once
    /// guard for driver.request_osr. Mirrors the OSR_ENTRIES keyspace:
    /// an answered-but-not-installed key stays here until poll_osr hands
    /// over the verdict.
    static OSR_REQUESTED: RefCell<std::collections::HashSet<(u64, u32)>> =
        RefCell::new(std::collections::HashSet::new());
    /// fused-loop leaf 18: (fn_key, header) → delayed-enqueue poll count
    /// for the MONO-CALL evidence gate. An entry > 0 means the enqueue was
    /// postponed while a candidate Call site's feedback cell was still
    /// Empty; the count bounds the wait (8 polls) so a site that never
    /// records cannot starve the OSR compile.
    static OSR_MONO_DELAY: RefCell<HashMap<(u64, u32), u32>> =
        RefCell::new(HashMap::new());
    /// gh #415 (fix/415-reosr-dict): (fn_key, header) pairs that have ALREADY
    /// completed one OSR transfer. A second poll hit for the same pair is
    /// answered NULL — the loop stays tier-0 for its remainder.
    ///
    /// Root cause (gh #415, the leaf-19 re-OSR Class-S break): the FIRST
    /// typed-OSR transfer into a build()-re-loop shape is byte-exact, but a
    /// SECOND transfer of the same (fn_key, header) — the re-OSR after the
    /// first tiered body exited — loses exactly one dict-store iteration
    /// (repro: dict_store_raw reloop_after_exit, '3000 2999' vs oracle
    /// '3000 3000'; deterministic on darwin, 1-in-3 on leaf-18, ubuntu
    /// clean — the lost key's INDEX varies with heap addresses run to run,
    /// pinning the fault to the transfer/continuation interplay in the
    /// typed-OSR extended route, not to the dict store). The mechanism is
    /// deep (typed header loop ↔ in-module baseline continuation ↔ GC
    /// timing); the honest gate removes the broken half of the path while
    /// keeping leaf-19's gain (the FIRST transfer still rides the typed
    /// OSR body; every later iteration of that loop shape stays tier-0,
    /// which is byte-exact with the reference BY CONSTRUCTION — tier-0
    /// is the conformance baseline). Kill switch: APX_OSR_REENTRY=1
    /// restores the ungated re-OSR (the pre-fix behavior) for A/B runs.
    static OSR_TRANSFERRED: RefCell<std::collections::HashSet<(u64, u32)>> =
        RefCell::new(std::collections::HashSet::new());
}

/// OSR registry probe (the h_osr_poll host seam). `fn_key`/`header` come
/// from the compiled poll immediates. Steps:
/// 1. installed entry → return it;
/// 2. blacklisted / already-requested → null (poll fast path);
/// 3. header eligible (OSR_MAX_LIVE gate) → enqueue an OSR compile
///    through the background driver, remember the key as pending → null.
///
/// Only the process-global driver runs here; when the driver was never
/// started (tier-0 runs, unit tests) the registry stays empty.
fn osr_registry_lookup(fn_key: u64, header: u32) -> *const u8 {
    // hp-forloop A/B debug knob: APX_OSR_OFF=1 disables all OSR entries
    // (the poll fast path only) — used to isolate suspected OSR-body
    // bugs from desugar semantics. Never set in production runs.
    if std::env::var("APX_OSR_OFF")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return std::ptr::null();
    }
    let installed = OSR_ENTRIES.with(|m| {
        *m.borrow()
            .get(&(fn_key, header))
            .unwrap_or(&std::ptr::null())
    });
    if !installed.is_null() {
        // Leaf 4 (fused-loop) + stage-3 C2 (per-header keying): the
        // thrash gate. A typed OSR body that guard-fails on every
        // transfer accumulates h_deopt_note notes into the deopt.rs
        // machine; once that site pins Disabled the entry stops being
        // handed out — the shape stays boxed instead of paying
        // transfer+guard per re-entry. KEY SYMMETRY: this poll IS a
        // loop-header site, so it pins/consumes under
        // DeoptKey::Header(fn_key, header) — a guard-failing loop pins
        // only its own header, not the whole function. Fail-open on
        // BOTH levels: (a) any state except Disabled keeps the entry
        // (a Deferred site still OSRs; only the final pin cuts it off
        // — same finality as the tier-1 dispatch gate), (b) the Fn
        // fallback keeps a legacy fn-level pin (pre-stage-3 note
        // traffic, or any fn with no header keying) effective too.
        let header_pinned = ap_codegen_native::deopt::state_of_keyed(
            &ap_codegen_native::deopt::DeoptKey::Header(fn_key, header),
        ) == ap_codegen_native::deopt::TierState::Disabled;
        let fn_pinned = ap_codegen_native::deopt::state_of(fn_key)
            == ap_codegen_native::deopt::TierState::Disabled;
        if header_pinned || fn_pinned {
            return std::ptr::null();
        }
        // gh #415 (fix/415-reosr-dict): the re-OSR gate. This (fn_key,
        // header) already completed one transfer — a second entry hand-out
        // is the broken path (the leaf-19 re-OSR Class-S break: one dict
        // store lost per re-transfer). Answer null: this loop's remainder
        // runs tier-0 (the conformance-exact route). The first transfer
        // already captured the shape's performance win; APX_OSR_REENTRY=1
        // restores the ungated pre-fix behavior for A/B measurement.
        if std::env::var("APX_OSR_REENTRY").as_deref() != Ok("1")
            && OSR_TRANSFERRED.with(|s| s.borrow().contains(&(fn_key, header)))
        {
            return std::ptr::null();
        }
        return installed;
    }
    let requested = OSR_REQUESTED.with(|s| s.borrow().contains(&(fn_key, header)));
    if requested {
        // fused-loop leaf 12 (first-poll install): the compile may have
        // finished AFTER the requesting poll's same-poll drain — a cold
        // single-call fn has no later call boundary whose osr_poll_installs
        // would drain it. EVERY subsequent back-edge poll retries the
        // install for its own key (one driver probe per poll — the same
        // cost class as the null return it replaces; the installed-entry
        // fast path at the top takes over once the handle lands).
        if let Some(driver) = tierup::try_global() {
            if !driver.sync_mode() {
                if let Some(done) = driver.poll_osr(fn_key, header) {
                    match done {
                        Ok(h) => {
                            OSR_ENTRIES.with(|m| m.borrow_mut().insert((fn_key, header), h.ptr));
                            return h.ptr;
                        }
                        Err(()) => {
                            OSR_ENTRIES.with(|m| {
                                m.borrow_mut().insert((fn_key, header), std::ptr::null())
                            });
                            if tier_debug() {
                                eprintln!(
                                    "[OSR] fn_key={fn_key} header={header} compile FAILED at poll (blacklisted)"
                                );
                            }
                            return std::ptr::null();
                        }
                    }
                }
            }
        }
        return std::ptr::null();
    }
    // Route the compile through the driver (process-global only). A
    // missing driver (tier-0 run / sync-mode unit context without a
    // started driver) means no OSR — the loop keeps running tier-0.
    let Some(driver) = tierup::try_global() else {
        return std::ptr::null();
    };
    // The JitEntry for this fn_key owns the lowered cfg (the cache is
    // never evicted, so the def-pointer key resolves for any function
    // that ever reached the JIT route — a miss here means the poll was
    // compiled under a key whose cache row vanished, impossible today).
    let Some(je) = JIT_CACHE.with(|c| {
        let cache = c.borrow();
        cache
            .iter()
            .find_map(|(k, v)| (*k as u64 == fn_key).then(|| v.clone()).flatten())
    }) else {
        return std::ptr::null();
    };
    // Eligibility gate (reported, never silent).
    let plan = ap_codegen_native::osr::osr_plan(&je.cfg, cfg::BlockId(header));
    let eligible = matches!(
        &plan,
        ap_codegen_native::osr::OsrEligibility::Eligible { .. }
    );
    if !eligible {
        if tier_debug() {
            if let ap_codegen_native::osr::OsrEligibility::Ineligible { reason, live_count } = &plan
            {
                eprintln!(
                    "[OSR] fn_key={fn_key} header={header} INELIGIBLE live_count={live_count}: {reason}"
                );
            }
        }
        // Mark blacklisted so the poll never re-checks.
        OSR_ENTRIES.with(|m| m.borrow_mut().insert((fn_key, header), std::ptr::null()));
        OSR_REQUESTED.with(|s| s.borrow_mut().insert((fn_key, header)));
        return std::ptr::null();
    }
    // The driver requires an Arc'd completion consumer; enqueue with a
    // fresh in-flight set seeded from our requested keys.
    let mut in_flight = OSR_REQUESTED.with(|s| s.borrow().clone());
    // fused-loop leaf 19 (the D4 snapshot-at-enqueue discipline): FREEZE
    // the feedback cells on THIS (mutator/enqueueing) thread — the compiler
    // thread never reads live cells, and compile_osr_entry_typed's typed
    // admission probes (mono_dict_int_site / the infer DictGet typing arm)
    // consume exactly this slice. The snapshot rides the same
    // CompileRequest the tier-1 route uses (`snapshots`), zero new
    // surfaces. Byte-exact: the entries the typed admission refuses
    // (no hot dict site) compile identically to the pre-leaf boxed
    // fallback.
    let osr_snapshots: Vec<ap_codegen_native::feedback::CellSnapshot> =
        je.jit.feedback_cells.iter().map(|c| c.snapshot()).collect();
    // fused-loop leaf 18 (the MONO-CALL evidence gate): when the candidate
    // extended region carries a Call site whose feedback cell is still
    // EMPTY, DELAY this enqueue by one poll (return null WITHOUT marking
    // requested) — the first poll fires before the baseline body's first
    // h_call has recorded, and an enqueue now would one-shot-compile the
    // typed body with mono=false at the call site for the whole run.
    // Iterating once more tier-0 gives the site its first record; the next
    // poll enqueues with Mono(Func, _) evidence and the emitter emits the
    // mono lane. Pure-arith regions have no Call sites and never delay
    // (byte-identical with the pre-leaf-18 first-poll install). The bound
    // (leaf18_mono_delay_count) is starvation insurance: after 8 delayed
    // polls the enqueue proceeds regardless (the admission then reads
    // whatever the cells hold — the same evidence rule every other
    // snapshot probe uses).
    {
        let delay_key = (fn_key, header);
        let delayed = OSR_MONO_DELAY.with(|m| {
            let mut map = m.borrow_mut();
            let c = map.get(&delay_key).copied().unwrap_or(0);
            if c >= 8 {
                return false;
            }
            let Some(ext) = ap_codegen_native::region::find_boxed_call_region(&je.cfg, header)
            else {
                return false;
            };
            if ap_codegen_native::region::region_has_empty_call_site(&je.cfg, &ext, &osr_snapshots)
            {
                map.insert(delay_key, c + 1);
                true
            } else {
                map.remove(&delay_key);
                false
            }
        });
        if delayed {
            return std::ptr::null();
        }
    }
    let sent = driver.request_osr(
        fn_key,
        &je.cfg.name,
        header,
        je.cfg.clone(),
        osr_snapshots,
        &mut in_flight,
    );
    OSR_REQUESTED.with(|s| *s.borrow_mut() = in_flight);
    let _ = sent;
    // fused-loop leaf 12 (FIRST-POLL INSTALL, cold shape): the A-4 harness's
    // 36.3x row is a SINGLE-call function — the loop's back-edge polls fire
    // before any later jit_call_body boundary exists to drain the finished
    // compile, so the old install-at-call-boundary discipline left the whole
    // 3M-iteration loop running boxed. The enqueue above is an async-send;
    // this same-poll drain (only for THIS key) installs the entry on the
    // very next back-edge poll after the compile lands. Later polls find the
    // installed entry via the installed fast path at the top. Byte-exact:
    // identical to draining at a call boundary, just earlier; APX_SYNC_TIERUP
    // is untouched (sync mode never reaches the async enqueue).
    if !driver.sync_mode() {
        if let Some(done) = driver.poll_osr(fn_key, header) {
            match done {
                Ok(h) => {
                    OSR_ENTRIES.with(|m| m.borrow_mut().insert((fn_key, header), h.ptr));
                }
                Err(()) => {
                    OSR_ENTRIES.with(|m| m.borrow_mut().insert((fn_key, header), std::ptr::null()));
                    if tier_debug() {
                        eprintln!(
                            "[OSR] fn_key={fn_key} header={header} compile FAILED at first poll (blacklisted)"
                        );
                    }
                }
            }
        }
    }
    std::ptr::null() // install happens at the next call boundary or first-poll drain (above)
}

/// Drain finished OSR compiles for every requested-but-unanswered key
/// (called at each jit_call_body entry — the same poll discipline as the
/// tier-1 install). Installs handles / records blacklists.
fn osr_poll_installs() {
    let Some(driver) = tierup::try_global() else {
        return;
    };
    let mut pending: Vec<(u64, u32)> = OSR_REQUESTED.with(|s| {
        let set = s.borrow();
        OSR_ENTRIES.with(|m| {
            let installed = m.borrow();
            set.iter()
                .filter(|k| !installed.contains_key(k))
                .copied()
                .collect()
        })
    });
    pending.sort_unstable();
    for key in pending {
        if let Some(done) = driver.poll_osr(key.0, key.1) {
            match done {
                Ok(h) => {
                    OSR_ENTRIES.with(|m| m.borrow_mut().insert(key, h.ptr));
                }
                Err(()) => {
                    // Failed-tier-up-disables: blacklist the header.
                    OSR_ENTRIES.with(|m| m.borrow_mut().insert(key, std::ptr::null()));
                    if tier_debug() {
                        eprintln!(
                            "[OSR] fn_key={} header={} compile FAILED (blacklisted)",
                            key.0, key.1
                        );
                    }
                }
            }
        }
    }
}

/// 02.05e: join the background tier-up compiler (process exit seam).
/// Idempotent; a no-op when the driver never started (tier-0 runs).
pub fn shutdown_tierup_driver() {
    tierup::shutdown_global();
}

/// fp-rollout 03: resolve the effective dispatch tier for one call. The
/// explicit per-function override (when active) takes precedence over the
/// run-wide mode; no override → unchanged one-mode-per-run behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveTier {
    Tree,
    Bytecode,
    Adaptive,
}

pub fn effective_tier(entry: &crate::frame::FnEntry) -> EffectiveTier {
    match tier_override(entry) {
        Some(SeamTier::Tree) => EffectiveTier::Tree,
        Some(SeamTier::Bytecode) => EffectiveTier::Bytecode,
        Some(SeamTier::Adaptive) => EffectiveTier::Adaptive,
        None => {
            let mode = tier_mode();
            // gh #358 PA-lite: a previously auto-promoted code object stays
            // promoted (one-promotion-per-code-object cache; the pinned
            // state also stops the counting — no repeated hot-path tax).
            // PROMO_ANY short-circuits the map probe until the first trip
            // fires anywhere, so cold/kill-switched runs never touch it.
            if mode == TierMode::Tree
                && PROMO_ANY.load(Ordering::Relaxed) != 0
                && auto_promote_gate()
            {
                if let Some(t) = promo_pinned_tier(&entry.def) {
                    return t;
                }
            }
            if mode.bytecode_enabled() {
                EffectiveTier::Bytecode
            } else if mode.jit_enabled() {
                EffectiveTier::Adaptive
            } else {
                EffectiveTier::Tree
            }
        }
    }
}

// ---------------------------------------------------------------------------
// gh #358 PA-lite: hotness-triggered tree→bytecode auto-promotion.
// ---------------------------------------------------------------------------
//
// The primitive-perf campaign (#358 W1) established that the static Tree
// default makes the shipping dict-loop rows tree-dispatch-bound (280 ns/op
// vs 83 ns/op on the bytecode route — a 3.4x gap inside one binary). PA-lite
// closes the tier floor on the DEFAULT path: two trip points (call entry +
// tree-walker loop back-edge) count per code object; at threshold the entry
// pins to EffectiveTier::Bytecode and every SUBSEQUENT call rides the
// EXISTING bytecode dispatch arm (interp.rs call_function). The rung is
// semantics-preserving dispatch, not speculation: `call_body_bytecode`
// returning Ok(None) falls back to the tree-walker byte-identically (the
// lowerer-fallback contract), so there is NO deopt surface, no guards, no
// epoch discipline (the 02.05d backoff stays untouched). Tier-1 stays
// strictly opt-in (the bytecode→tier-1 rung is deliberately NOT wired here;
// the gh #359 background-install anomaly is unpinned and the tier-1 route
// still loses to bytecode on the target shape — DISCOUNT-TIER-PLAN §1.3).
//
// Kill-switch policy (APX_DICT_BULK_FACE OnceLock precedent):
// - `APX_AUTO_PROMOTE=0` pins the pure tree tier for the whole run — cold
//   runs behave byte-exactly like the pre-change build (zero counters, zero
//   table touches, zero output-channel footprint).
// - an explicit `APX_TIER=<mode>` (or a CLI `--tier`) suppresses
//   auto-promotion entirely (explicit mode wins; the counters never bump).
// - `APX_AUTO_PROMOTE=tier1` is REJECTED loudly: the tier-1 rung stays
//   adaptive-only until the #359 pin lands.
// - `APX_AUTO_PROMOTE_TRIPS=<n>` overrides the threshold (gate/tuning hook);
//   `APX_AUTO_PROMOTE_STATS=1` prints the [AUTO-PROMO] exercise line.
//
// CONCURRENCY (PA-3 race-stress note): ALL promotion state is thread-local
// (no Cell/RefCell ever crosses a thread boundary and no shared Arc<FnEntry>
// carries counters). The table key is the code-object identity
// (Arc::as_ptr(&def)) — the exact key `tier_override` and the bytecode
// BC_CACHE already use, so a second worker thread simply re-counts and
// re-promotes against its own BC_CACHE. Promotion only CHANGES DISPATCH;
// every tier resolves through the same lowerer-fallback contract, so no
// thread can observe a semantic difference from another's promotion state.

/// Calls on one code object that trip promotion (call-entry counter).
/// Tuned against the committed bench's call pattern (each timed workload
/// runs warmup + best-of-5 = 6 calls): trip 4 promotes calls 4-6 (the
/// timed majority) while keeping the first calls cold, and any def called
/// from a hot loop body trips within a few iterations (the counter bumps
/// at the dispatch site regardless of the CALLER's tier — a promoted
/// emit() calling str_join still counts str_join's own entries).
const AUTO_PROMOTE_CALL_TRIP: u32 = 4;
/// Loop back-edges on one code object that trip promotion (the p09 shape:
/// ~6 calls never fire the call counter; the 6144-step back-edge fires
/// inside the FIRST (warmup) call, so every timed run rides bytecode.
/// Harness-level clocks: the bench emit() wrapper's 5-step timing loop
/// crosses the threshold on its second call, which is what lifts the p06
/// join/split windows onto the bytecode route).
const AUTO_PROMOTE_LOOP_TRIP: u32 = 8;

/// One code object's promotion state (thread-local table cell).
#[derive(Default)]
struct PromoCell {
    calls: u32,
    steps: u32,
    /// Some(tier) once the trip fired (one-promotion-per-code-object:
    /// never un-pins, never thrashes).
    tier: Option<EffectiveTier>,
}

/// The promotion cache: code-object identity (`Arc<FnDef>` pointer — the
/// same key `tier_override`, the bytecode BC_CACHE, and the JIT cache
/// already use) → pinned tier + counters. Thread-local by construction
/// (see the CONCURRENCY note above). Address recycling of a dropped
/// Arc<FnDef> (nested defs are deduped per defining frame, so entries
/// live for the run) would only re-promote a NEW body of the same age —
/// the BC_CACHE key carries the identical, accepted risk, and the rung is
/// dispatch-only, so no semantic difference follows.
thread_local! {
    static PROMO_TABLE: RefCell<HashMap<usize, PromoCell>> = RefCell::new(HashMap::new());
}

/// Process-global exercise counters (relaxed; printed under
/// APX_AUTO_PROMOTE_STATS=1).
static PROMO_COUNT: AtomicU64 = AtomicU64::new(0);
static PROMO_FALLBACKS: AtomicU64 = AtomicU64::new(0);

/// Process-pinned policy read (OnceLock; `set_var` mid-run is not supported
/// — the APX_DICT_BULK_FACE precedent). A rejected value is LOUD (aborts
/// the run via `init_auto_promote` at the init seam) instead of silently
/// disabling the feature. Value = kill-switch ON (APX_AUTO_PROMOTE!=0).
fn auto_promote_killswitch() -> Result<bool, String> {
    static POLICY: std::sync::OnceLock<Result<bool, String>> = std::sync::OnceLock::new();
    POLICY
        .get_or_init(|| match std::env::var("APX_AUTO_PROMOTE") {
            Ok(v) if v == "0" || v.eq_ignore_ascii_case("false") => Ok(false),
            Ok(v) if v.eq_ignore_ascii_case("tier1") => Err(
                "APX_AUTO_PROMOTE=tier1 rejected: the bytecode→tier-1 rung is \
                 adaptive-only until the gh #359 background-install anomaly is \
                 pinned (DISCOUNT-TIER-PLAN §1)"
                    .to_string(),
            ),
            Ok(_) => Ok(true),
            Err(_) => Ok(true),
        })
        .clone()
}

thread_local! {
    /// Per-thread dispatch gate, pinned at the init seam (`init_tier` →
    /// `init_auto_promote`): 0 = unresolved, 1 = promotion OFF this run
    /// (kill-switch, explicit `--tier`/`APX_TIER`, or never-init),
    /// 2 = promotion live. ONE Cell read per call / per back-edge — the
    /// cold default path pays a predicted branch, no env lookups.
    /// Scheduler worker threads (spawned without `init_tier`) resolve 0
    /// against the process-pinned policy once, then cache locally.
    static PROMO_GATE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Process-pinned gate value (1/2), set by the FIRST `init_auto_promote`.
/// Unset (never-init embedder) resolves to 1 = historical behavior.
static PROMO_PROC: std::sync::OnceLock<u8> = std::sync::OnceLock::new();

/// gh #639: the kill-switch policy VALUE (not the thread gate) for seams
/// outside the tier dispatch that must honor the same contract. Public
/// read-only face of `auto_promote_killswitch`: `Ok(true)` = the switch is
/// ON (auto-promotion allowed / unset), `Ok(false)` = `APX_AUTO_PROMOTE=0`
/// pinned a zero-footprint run, `Err(msg)` = the loud tier1 rejection.
/// The gh #578 module-bytecode lane consults this in `module_bc_enabled`
/// (bytecode_interp.rs): the gh358 zero-footprint contract predates the
/// module lane — "kill-switch OFF" must route NO bytecode anywhere,
/// module bodies included, or [BC-STATS] leaks a compile the pin forbids.
pub fn auto_promote_killswitch_value() -> Result<bool, String> {
    auto_promote_killswitch()
}

/// Set once the FIRST promotion pins anywhere (one relaxed load in
/// `effective_tier`; a run that never promotes never touches the map).
static PROMO_ANY: AtomicU64 = AtomicU64::new(0);

/// Validate/pin the policy + resolve this thread's gate at the init seam
/// (called FIRST from `init_tier`, before TIER_MODE is written, so a
/// rejected value aborts the run and no call can observe an unresolved
/// gate). `explicit` = a tier was NAMED this run (`--tier` CLI via
/// tier_flag, or `APX_TIER` env — including an explicit `--tier 0`/`tree`):
/// an explicit mode wins and suppresses auto-promotion entirely
/// (DISCOUNT-TIER-PLAN §1.4 — the opt-in knobs keep their meaning).
pub fn init_auto_promote(explicit: bool) {
    if let Err(msg) = auto_promote_killswitch() {
        eprintln!("antipythony: error: {msg}");
        std::process::exit(2);
    }
    let on = !explicit && auto_promote_killswitch().unwrap_or(false);
    let v = if on { 2 } else { 1 };
    let _ = PROMO_PROC.set(v);
    PROMO_GATE.with(|g| g.set(v));
}

fn trip_thresholds() -> (u32, u32) {
    static TH: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();
    *TH.get_or_init(|| {
        let t = std::env::var("APX_AUTO_PROMOTE_TRIPS")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(0);
        if t > 0 {
            (t, t)
        } else {
            (AUTO_PROMOTE_CALL_TRIP, AUTO_PROMOTE_LOOP_TRIP)
        }
    })
}

/// The dispatch gate: promotion fires ONLY when the run-wide mode resolves
/// to plain Tree via the DEFAULT (no explicit `--tier`/`APX_TIER`) and the
/// kill-switch is ON — all three conditions collapsed into the one
/// init-seam-pinned byte above. An explicit APX_TIER mode keeps today's
/// opt-in-knob meaning and suppresses auto-promotion entirely
/// (DISCOUNT-TIER-PLAN §1.4). An unresolved gate (0 — a never-init
/// embedder driving call bodies directly) stays OFF: historical behavior.
#[inline]
fn auto_promote_gate() -> bool {
    let v = PROMO_GATE.with(|g| g.get());
    if v != 0 {
        return v == 2;
    }
    // Unresolved on this thread (a scheduler worker: threads spawn without
    // init_tier). Answer from the process-pinned value; until it exists,
    // stay OFF (historical behavior) WITHOUT caching, so the first init on
    // the main thread still reaches later worker calls.
    match PROMO_PROC.get() {
        Some(&p) => {
            PROMO_GATE.with(|g| g.set(p));
            p == 2
        }
        None => false,
    }
}

fn promo_key(def: &Arc<ap_ir::item::FnDef>) -> usize {
    Arc::as_ptr(def) as usize
}

/// The pinned tier for a code object, if this thread already promoted it.
fn promo_pinned_tier(def: &Arc<ap_ir::item::FnDef>) -> Option<EffectiveTier> {
    PROMO_TABLE.with(|t| t.borrow().get(&promo_key(def)).and_then(|c| c.tier))
}

/// Call-entry trip point. Bumps the per-code-object call counter AFTER the
/// tier for THIS call resolved (the trip promotes SUBSEQUENT calls — the
/// plan's "set the entry's resolved tier for subsequent calls"). No-op —
/// not even a table touch — when the gate is off: the cold-run path stays
/// byte-identical to the pre-change build.
pub fn auto_promote_note_call(def: &Arc<ap_ir::item::FnDef>) {
    if !auto_promote_gate() {
        return;
    }
    let (call_trip, _) = trip_thresholds();
    let key = promo_key(def);
    PROMO_TABLE.with(|t| {
        let mut t = t.borrow_mut();
        let cell = t.entry(key).or_default();
        if cell.tier.is_some() {
            return; // pinned: counting stopped (no repeat tax, no thrash)
        }
        cell.calls = cell.calls.saturating_add(1);
        if cell.calls >= call_trip {
            cell.tier = Some(EffectiveTier::Bytecode);
            PROMO_COUNT.fetch_add(1, Ordering::Relaxed);
            PROMO_ANY.store(1, Ordering::Relaxed);
        }
    });
}

/// Loop back-edge trip point (tree-walker `Stmt::For`): bumps the shared
/// per-code-object step counter; at threshold the enclosing function body
/// pins to Bytecode for subsequent calls. Frame-keyed (a zero key — module
/// frames, comprehension pseudo-frames — never counts: the module frame
/// runs once and comp pseudo-frames have no FnEntry dispatch, which is
/// exactly why dict.build is UNAFFECTED, gh #362).
pub fn auto_promote_note_loop(fn_key: usize) {
    if fn_key == 0 || !auto_promote_gate() {
        return;
    }
    let (_, loop_trip) = trip_thresholds();
    PROMO_TABLE.with(|t| {
        let mut t = t.borrow_mut();
        let cell = t.entry(fn_key).or_insert(PromoCell {
            calls: 0,
            steps: 0,
            tier: None,
        });
        if cell.tier.is_some() {
            return;
        }
        cell.steps = cell.steps.saturating_add(1);
        if cell.steps >= loop_trip {
            cell.tier = Some(EffectiveTier::Bytecode);
            PROMO_COUNT.fetch_add(1, Ordering::Relaxed);
            PROMO_ANY.store(1, Ordering::Relaxed);
        }
    });
}

/// Record a promoted body whose lowerer REJECTED the shape (the
/// `Ok(None)` tree fallback rode — semantically byte-identical, but the
/// promotion delivered nothing for this body; observable in the
/// [AUTO-PROMO] line).
pub fn auto_promote_note_lower_fallback(def: &Arc<ap_ir::item::FnDef>) {
    if !auto_promote_gate() {
        return;
    }
    if promo_pinned_tier(def) == Some(EffectiveTier::Bytecode) {
        PROMO_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    }
}

fn auto_promote_stats() -> bool {
    std::env::var("APX_AUTO_PROMOTE_STATS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// One-line exercise report (called from `report_line`). Zero footprint
/// unless the knob is on AND promotion machinery actually ran — a
/// kill-switch-off or cold run prints nothing (own APX_AUTO_PROMOTE_STATS
/// knob, mirroring the [FUSED-CLOCK]/[TIER1-GET-STEPS] convention so no
/// existing [TIER-STATS] byte contract moves).
pub fn auto_promo_stats_line() -> Option<String> {
    if !auto_promote_stats() {
        return None;
    }
    let promos = PROMO_COUNT.load(Ordering::Relaxed);
    let fallbacks = PROMO_FALLBACKS.load(Ordering::Relaxed);
    if promos == 0 && fallbacks == 0 {
        return None;
    }
    Some(format!(
        "[AUTO-PROMO] promos={promos} lower_fallbacks={fallbacks} \
         call_trip={} loop_trip={}",
        trip_thresholds().0,
        trip_thresholds().1
    ))
}

/// Count one call by its effective tier (no-op unless the override table
/// is active — keeps the default dispatch hot path free of atomics).
pub fn note_effective_exec(tier: EffectiveTier) {
    if tier_seam_active() {
        match tier {
            EffectiveTier::Tree => note_seam_exec(SeamTier::Tree),
            EffectiveTier::Bytecode => note_seam_exec(SeamTier::Bytecode),
            EffectiveTier::Adaptive => note_seam_exec(SeamTier::Adaptive),
        }
    }
}

fn tier_debug() -> bool {
    std::env::var("APX_TIER_DEBUG")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// JIT-CALLSITE-SEAM feasibility spike kill switch (read ONCE at the first
/// call — the F1 OnceLock discipline, never a per-call env lookup). Default
/// OFF: every spike face is byte-invisible until APX_CALL_PLAN=1.
fn call_plan_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("APX_CALL_PLAN").as_deref() == Ok("1"))
}

// ---------------------------------------------------------------------------
// 02.05a-residual: JIT-exercise counters. The t08 byte-identity suite proves
// TRANSPARENCY, not EXERCISE — the dispatch arm could silently fall back to
// the tree-walker everywhere and still pass. These process-global counters
// make the routing observable: compiles (lowering+baseline succeeded),
// fallbacks (lowering rejected — the fallback table), execs (jit_call_body
// actually ran compiled code). Printed once per process as a single
// machine-parseable stderr line under APX_TIER_STATS=1 (report_line), so the
// mode-pair differential runner can build the per-probe exercise table
// without touching the conformance output channels.
// ---------------------------------------------------------------------------

/// Bodies whose lowering + baseline compile SUCCEEDED (cache-insert path).
static JIT_COMPILES: AtomicU64 = AtomicU64::new(0);
/// Bodies whose lowering was REJECTED (fallback-table insert).
static JIT_FALLBACKS: AtomicU64 = AtomicU64::new(0);
/// jit_call_body invocations that RAN compiled code (cache hits + first
/// calls on a fresh compile; the actual exercise count).
static JIT_EXECS: AtomicU64 = AtomicU64::new(0);

/// 02.05d: read the process-wide exec counter as the deopt backoff's
/// progress signal. Monotonic and cheap (one relaxed load per tier-up
/// probe); per-function fairness comes from the per-key epoch word —
/// this is only the "has enough work happened since" term of
/// `tier_up_allowed`.
fn jit_execs_now() -> u64 {
    JIT_EXECS.load(Ordering::Relaxed)
}

/// Read the stats knobs once per call site (cheap env lookups; the stats
/// path is diagnostic-only).
fn tier_stats() -> bool {
    std::env::var("APX_TIER_STATS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Emit the one-line exercise report when APX_TIER_STATS=1. Called from
/// run_module's exit seam so the counts cover the whole module run.
pub fn report_line() {
    // fp-superinstructions: opt-in top-20 pair/triple histogram (stderr).
    // Reads APX_BP_STATS itself — independent of the APX_TIER_STATS knob
    // below (which must NOT gate the histogram).
    if let Some(line) = crate::bytecode_interp::bp_hist_line() {
        eprintln!("{line}");
    }
    // fp-rollout 03: per-function override exercise proof. Emitted only
    // when an explicit override was installed (no default footprint).
    if let Some(line) = seam_stats_line() {
        eprintln!("{line}");
    }
    // gh #358 PA-lite: the auto-promotion exercise line — emitted BEFORE
    // the APX_TIER_STATS early-return (own APX_AUTO_PROMOTE_STATS knob:
    // zero footprint otherwise, and [BC-STATS] proof needs no extra opt-in
    // beyond what already gates it).
    if let Some(line) = auto_promo_stats_line() {
        eprintln!("{line}");
    }
    if !tier_stats() && !ap_obj::dict::probe_stats_enabled() {
        return;
    }
    eprintln!(
        "[TIER-STATS] compiles={} fallbacks={} execs={}",
        JIT_COMPILES.load(Ordering::Relaxed),
        JIT_FALLBACKS.load(Ordering::Relaxed),
        JIT_EXECS.load(Ordering::Relaxed),
    );
    // P09 tier-1 Stage A: the subscript helper-dispatch split (how many
    // Subscript sites ran the dict-specialized helper vs the generic
    // host seam — the before/after evidence line for the leaf report).
    let (dict_hits, generic) = ap_codegen_native::runtime::subscript_dispatch_stats();
    if dict_hits > 0 || generic > 0 {
        eprintln!("[SUBSCRIPT-DISPATCH] dict_helper={dict_hits} generic={generic}");
    }
    // P09 D5 (unboxed-slot region body): the per-element typed-loop
    // counter (advances once per smi IterNext step on the fast path).
    // Emitted only when nonzero (shapes without typed loops print
    // nothing, keeping the line set stable for existing parsers).
    let elem_steps = ap_codegen_native::runtime::tier1_elem_steps();
    if elem_steps > 0 {
        eprintln!("[TIER1-ELEM-STEPS] steps={elem_steps}");
    }
    // P09 D7 (raw-smi dict-cursor pull): the raw-path selection counter
    // (advances once per element the raw seam CLAIMED). Flat under
    // APX_NO_RAW_ITER=1 while ELEM-STEPS advances — the A/B proof.
    let raw_steps = ap_codegen_native::runtime::tier1_raw_steps();
    if raw_steps > 0 {
        eprintln!("[TIER1-RAW-STEPS] steps={raw_steps}");
    }
    // gh #196 (raw-pull extension to values()): the values-path selection
    // counter — same A/B contract as RAW-STEPS (flat under
    // APX_NO_RAW_ITER=1 while ELEM-STEPS advances).
    let raw_val_steps = ap_codegen_native::runtime::tier1_raw_val_steps();
    if raw_val_steps > 0 {
        eprintln!("[TIER1-RAWVAL-STEPS] steps={raw_val_steps}");
    }
    // gh #268 wall 4: the per-family raw-pull selection counters (the
    // RAW/RAWVAL split generalized — one counter per claimed non-dict
    // family). Same A/B contract: flat under APX_NO_RAW_ITER=1 while
    // ELEM-STEPS advances. Nonzero-only (line-set stability).
    let raw_list_steps = ap_codegen_native::runtime::tier1_raw_list_steps();
    if raw_list_steps > 0 {
        eprintln!("[TIER1-RAWLIST-STEPS] steps={raw_list_steps}");
    }
    let raw_tuple_steps = ap_codegen_native::runtime::tier1_raw_tuple_steps();
    if raw_tuple_steps > 0 {
        eprintln!("[TIER1-RAWTUPLE-STEPS] steps={raw_tuple_steps}");
    }
    let raw_range_steps = ap_codegen_native::runtime::tier1_raw_range_steps();
    if raw_range_steps > 0 {
        eprintln!("[TIER1-RAWRANGE-STEPS] steps={raw_range_steps}");
    }
    let raw_set_steps = ap_codegen_native::runtime::tier1_raw_set_steps();
    if raw_set_steps > 0 {
        eprintln!("[TIER1-RAWSET-STEPS] steps={raw_set_steps}");
    }
    // Stage B' (gh #196): the raw-getitem path-selection counter (advances
    // once per subscript h_subscript_dict_t CLAIMED on the widened i64
    // seam). Flat under APX_NO_RAW_GETITEM=1 while the boxed twin serves
    // the elements — the same A/B proof shape as RAW-STEPS/RAWVAL-STEPS.
    let subscript_steps = ap_codegen_native::runtime::tier1_subscript_steps();
    if subscript_steps > 0 {
        eprintln!("[TIER1-SUBSCRIPT-STEPS] steps={subscript_steps}");
    }
    // gh #268 wall 1: the WIDENED dict STORE seam selection counter
    // (advances once per store h_set_subscript_dict_t CLAIMED on the
    // full-i64 seam). Flat under APX_NO_RAW_SETITEM=1 while the boxed
    // twin serves the stores — the same A/B proof shape as
    // TIER1-SUBSCRIPT-STEPS (nonzero-only, line-set stability).
    let set_subscript_steps = ap_codegen_native::runtime::tier1_set_subscript_steps();
    if set_subscript_steps > 0 {
        eprintln!("[TIER1-SET-SUBSCRIPT-STEPS] steps={set_subscript_steps}");
    }
    // gh #196 Stage B-prime sibling: the fused d.get TYPED-seam selection
    // counter (advances once per get h_dict_get_bit_t served). Flat under
    // APX_NO_RAW_GET=1 while the boxed twin keeps serving — the A/B
    // proof (same nonzero-only line-set convention as RAW/RAWVAL).
    let get_steps = ap_codegen_native::runtime::tier1_get_steps();
    if get_steps > 0 {
        eprintln!("[TIER1-GET-STEPS] steps={get_steps}");
    }
    // P09 tier-1 Stage C: the mono-key probe-cache hit rate (the
    // lock-free-serve share of eligible dict reads). Stage C2: the
    // multi-key table's own tally (the distinct-key bench shapes).
    if ap_obj::dict::probe_stats_enabled() {
        let (h, m) = ap_obj::dict::probe_cache_stats();
        let (mh, mm) = ap_obj::dict::mk_probe_stats();
        eprintln!("[DICT-PROBE-CACHE] hits={h} locked={m} mk_hits={mh} mk_locked={mm}");
    }
    // 02.05e: the background driver's tier-state histogram (only when the
    // driver was actually started this run).
    if let Some(line) = tierup::stats_line() {
        eprintln!("{line}");
    }
    // 02.05f: the OSR transfer counter (own APX_OSR_STATS knob — the
    // conformance channels stay untouched without it).
    if let Some(line) = ap_codegen_native::runtime::osr_stats_line() {
        eprintln!("{line}");
    }
    // fast-path leaf 02: the bytecode dispatch counters (only nonzero when
    // --tier bytecode was active — a toggle-off run prints nothing here).
    if let Some(line) = crate::bytecode_interp::bc_stats_line() {
        eprintln!("{line}");
    }
}

// ===========================================================================
// Host callbacks — every Python-visible op through the tree-walker's own
// surfaces (byte-identity by construction).
// ===========================================================================

/// Host state one JIT frame runs against (ptr-shared via
/// ExecCtx::host_data — the runtime ABI carries no Rust generics).
/// 02.06: `pub` — the AOT dispatch arm (aot_runtime::call_body) runs the
/// SAME host surfaces; a separate private clone would be a byte-identity
/// drift surface, not a seam.
pub struct HostState {
    pub(crate) interp: Arc<Interpreter>,
    pub(crate) frame: Arc<Frame>,
    /// Interned name table in compile-assigned id order.
    pub(crate) names: Vec<String>,
}

impl HostState {
    /// 02.06: the AOT arm's constructor (same shape as jit_call_body's).
    pub fn new(interp: Arc<Interpreter>, frame: Arc<Frame>, names: Vec<String>) -> Self {
        HostState {
            interp,
            frame,
            names,
        }
    }
}

/// 02.06: the host callbacks the AOT dispatch arm runs its bodies with —
/// the SAME function pointers `host_callbacks()` hands the JIT route
/// (byte-identity by construction; a fork here would be a transparency
/// divergence between `antipythony run` and the built binary).
pub fn aot_host_callbacks() -> HostCallbacks {
    host_callbacks()
}

/// 02.06: frame → slot sync for the AOT arm (load_slots_into_ctx).
pub fn aot_load_slots(ctx: &mut ExecCtx, frame: &Frame, names: &[String]) {
    load_slots_into_ctx(ctx, frame, names);
}

/// 02.06: slot → frame sync for the AOT arm (store_slots_into_frame).
pub fn aot_store_slots(frame: &Frame, names: &[String], ctx: &ExecCtx, frame_rc: &Arc<Frame>) {
    store_slots_into_frame(frame, names, ctx, frame_rc);
}

/// 02.06: PyException → ExceptionValue rebuild for the AOT arm (rebuild).
pub fn aot_rebuild(ev: PyException) -> crate::exc_hier::ExceptionValue {
    rebuild(ev)
}

/// gh #428: build the chained exception VALUE for a JIT-routed explicit
/// raise. Byte-exact discipline mirrors the tree Raise arm (interp.rs
/// fp-exceptions block) and the bytecode raise_op:
/// 1. build the raised exception's own EV via `exception_value_of_instance`
///    (the SAME conversion jit_call_body already ran — identity, args and
///    the user `__str__` pickle stay byte-identical);
/// 2. if neither context nor cause is set yet, chain the IN-FLIGHT
///    candidate (`in_flight` — the exception instance a region dispatch
///    staged, i.e. the exception the handler body / finally is handling;
///    CPython holds it current through that body) under the tree arm's
///    exact self-chain guard — a bare re-raise of the in-flight exception
///    must not chain itself (CPython keeps the chain empty there);
/// 3. materialize `__context__` / `__cause__` / `__suppress_context__` on
///    the carried instance so every Python-visible read arm sees the chain.
/// A non-exception payload (defensive: a body raising a non-exception
/// value) passes through untouched — the boundary conversion reports it
/// exactly as the pre-fix path did.
fn raise_with_context_impl(raw: &Value, in_flight: Option<Value>) -> Value {
    let Ok(mut ev) = crate::interp::exception_value_of_instance_pub(raw) else {
        return raw.clone();
    };
    if ev.context.is_none() && ev.cause.is_none() {
        if let Some(candidate) = in_flight {
            let prev = match crate::interp::exception_value_of_instance_pub(&candidate) {
                Ok(p) => p,
                Err(_) => return finish_raise_instance(ev, raw),
            };
            // Self-chain guard: a bare/named RE-RAISE of the in-flight
            // exception must NOT chain it to itself (identical to the tree
            // Raise arm: same carried instance object, or BOTH instance-less
            // with same class + raise_line + arity).
            let same_inst = ev
                .instance
                .as_ref()
                .zip(prev.instance.as_ref())
                .map(|(a, b)| match (a, b) {
                    (Value::Obj(x), Value::Obj(y)) => std::sync::Arc::ptr_eq(x, y),
                    _ => false,
                })
                .unwrap_or(false);
            let is_same = same_inst
                || (ev.instance.is_none()
                    && prev.instance.is_none()
                    && ev.class == prev.class
                    && ev.raise_line == prev.raise_line
                    && ev.args.len() == prev.args.len());
            if !is_same && (prev.class != "StopIteration" || !prev.args.is_empty()) {
                ev.context = Some(Box::new(prev));
            }
        }
    }
    finish_raise_instance(ev, raw)
}

/// Materialize the chain dunders on the raised instance and return the
/// instance VALUE the boundary parks (identity-preserving for an
/// instance-form raise; the tree route's exception_instance fallback for
/// a class-form raise).
fn finish_raise_instance(ev: crate::exc_hier::ExceptionValue, raw: &Value) -> Value {
    if ev.context.is_some() || ev.cause.is_some() {
        if let Some(Value::Obj(io)) = &ev.instance {
            let mut a = io.attrs.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(ctx_v) = &ev.context {
                let _ = a.set(
                    Value::Str(ap_obj::PyString::new("__context__")),
                    crate::interp::exception_instance_pub(ctx_v),
                );
            }
            if let Some(cause) = &ev.cause {
                let _ = a.set(
                    Value::Str(ap_obj::PyString::new("__cause__")),
                    crate::interp::exception_instance_pub(cause),
                );
            }
            let _ = a.set(
                Value::Str(ap_obj::PyString::new("__suppress_context__")),
                Value::Bool(ev.cause.is_some()),
            );
        }
    }
    // The raise surface: keep the raised instance's IDENTITY when the raise
    // came from one (the boundary conversion reads the instance back), or
    // mint one via the tree route's exception_instance fallback so the
    // materialized chain attrs are Python-visible on the object the handler
    // binds. exception_instance_pub is total (always an Obj for an EV).
    match &ev.instance {
        Some(v @ Value::Obj(_)) => v.clone(),
        _ => {
            let _ = raw;
            crate::interp::exception_instance_pub(&ev)
        }
    }
}

/// gh #428: install the tier-1/adaptive raise chaining into
/// ap-codegen-native (the chain semantics live HERE with the interpreter's
/// exception machinery; the codegen helper calls back through the
/// host-installed fn pointer — ap-codegen-native cannot depend on ap-run).
/// Called from `init_tier` (once per process, next to the other runtime
/// seam installs); a second call is a no-op (the flag is idempotent).
pub fn install_inflight_chain() {
    INFLIGHT_CHAIN_INSTALLED.with(|c| {
        if c.get() {
            return;
        }
        c.set(true);
        ap_codegen_native::runtime::set_raise_with_context(Some(raise_with_context_impl));
        ap_codegen_native::clif::set_raise_helper_name("apjit_raise_with_context");
        // gh #432: wire the interpreter-latch reader. A HELPER failure on
        // the adaptive route (IndexError from `[][5]`, a dict.get KeyError,
        // an attr protocol error, ...) parks a PyException on
        // ctx.pending_exc and stages NO instance slot, so the staged-slot
        // in-flight candidate is None when a finally-raise needs the chain.
        // CPython holds the unwinding exception current through the
        // finally (gh #99's latch on the tree route); the interpreter's
        // own current_exception latch IS that record on every route — read
        // it here and hand the converter its instance Value. Each call
        // materializes fresh (one exception_instance hop per raise that
        // chains; the instance carries __ap_tb__ so the render matches the
        // tree route's catch-entry state).
        ap_codegen_native::runtime::set_in_flight_exc_reader(Some(|| {
            let interp = crate::interp::current_interp_handle();
            let latched = interp
                .current_exception
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            latched.map(|ev| crate::interp::exception_instance_pub(&ev))
        }));
        // gh #432: the pending-record converter — a HELPER failure's parked
        // PyException is the in-flight exception a finally-raise must chain
        // (and replace). rebuild() + exception_instance_pub give it the
        // same instance face the tree route's dispatch latch would.
        ap_codegen_native::runtime::set_pending_exc_value_reader(Some(|py| {
            let ev = rebuild(py.clone());
            Some(crate::interp::exception_instance_pub(&ev))
        }));
    });
}

/// Read the HostState out of an ExecCtx (raw-pointer seam).
fn host(ctx: &mut ExecCtx) -> &mut HostState {
    // SAFETY: ctx.host_data was set to the raw pointer of the caller's live
    // Box<HostState> (jit_call_body / aot_runtime::call_body) before the compiled
    // code runs and is not nulled or overwritten while this accessor is called,
    // so the recovery is to the unique live HostState behind &mut ctx.
    unsafe {
        let p = ctx.host_data as *mut HostState;
        &mut *p
    }
}

/// PERF-R1 ghoist: the mutation epoch of the EXECUTING frame's globals dict
/// (the dict jit_lookup_global resolves names against). None when no host
/// state is parked on the ctx (unit tests) — the check helper then treats
/// every pass as first-pass and re-resolves (conservative, never wrong).
pub(crate) fn globals_epoch_for_ghoist(ctx: &mut ExecCtx) -> Option<u64> {
    if ctx.host_data.is_null() {
        return None;
    }
    let frame = &host(ctx).frame;
    Some(frame.globals.mutation_epoch())
}

/// Flatten a Flow into the seam error string (the same rendering the
/// other JIT seams produce: "Class: message" via ExceptionValue::py_str).
fn flow_flat(f: &crate::Flow) -> String {
    match f {
        crate::Flow::Raise(ev) => {
            let class = intern_class(&ev.class);
            let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
            format!("{}: {}", ev.class, probe.py_str().unwrap_or_default())
        }
        _ => "SystemError: non-raise Flow in JIT dict.get".to_string(),
    }
}

/// Leak-once intern table for exception CLASS names: PyException's class
/// field is `&'static str`, and distinct class names per run are a small
/// bounded set (builtins + user exception classes) — unlike messages,
/// which stay owned Strings, so hot raise loops (t1_014: 2k raises) do
/// not grow memory per iteration.
fn intern_class(class: &str) -> &'static str {
    thread_local! {
        static INTERNED: RefCell<std::collections::HashMap<String, &'static str>> =
            RefCell::new(std::collections::HashMap::new());
    }
    INTERNED.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(s) = m.get(class) {
            return *s;
        }
        let leaked: &'static str = Box::leak(class.to_string().into_boxed_str());
        m.insert(class.to_string(), leaked);
        leaked
    })
}

fn flow_to_py(f: crate::Flow) -> PyException {
    match f {
        crate::Flow::Raise(ev) => {
            // gh #250 part A: carry the tb frames the nested interpreter
            // call already recorded (callee frame-exit inserts) through the
            // flattened payload — jit_call_body's boundary rebuild
            // re-attaches them. Without this the PyException hop dropped
            // every JIT'd callee's traceback frame (deep-raise shapes
            // showed the caller + module frames only).
            let mut py = PyException::new(intern_class(&ev.class), str_args(&ev));
            py.tb_frames = ev.tb;
            py
        }
        _ => PyException::new("SystemError", "non-raise Flow in JIT helper"),
    }
}

/// `str(exc)` payload text (args joined; the from_py reconstruction makes
/// this byte-identical to the tree-walker's exception rendering).
fn str_args(ev: &crate::exc_hier::ExceptionValue) -> String {
    let class: &'static str = intern_class(&ev.class);
    let probe = crate::exc_hier::ExceptionValue::new(class, ev.args.clone());
    probe.py_str().unwrap_or_default()
}

/// Build the reconstructed ExceptionValue for a caught JIT exception.
/// from_py packs the message as args[0] (str), mirroring Flow::from_py —
/// the same adaptation the builtin surfaces already use.
fn rebuild(ev: PyException) -> crate::exc_hier::ExceptionValue {
    crate::exc_hier::ExceptionValue::from_py(ev)
}

fn jit_lookup_global(
    ctx: &mut ExecCtx,
    slot: u32,
    name_idx: u32,
    dst_slot: u32,
) -> Result<(), PyException> {
    let name = host(ctx).names[name_idx as usize].clone();
    let h = host(ctx);
    // NOTE: the JIT route is only dispatched for bodies whose lowering
    // succeeded, and the cfg stage routes ANY name not in its local set
    // through LoadGlobal — module-level names included. Locals were already
    // synced into ctx.slots at entry, and temps live ABOVE the local slots,
    // so reading frame.locals here would alias the same storage the JIT is
    // writing through its own slots; skip it and resolve through the
    // tree-walker's full chain.
    let res = crate::interp::lookup_name_pub(&h.interp, &h.frame, &name);
    match res {
        Ok(v) => {
            ctx.slots[dst_slot as usize] = v;
            // 02.05b GlobalIC: record the loaded tag at this site.
            let v = ctx.slots[dst_slot as usize].clone();
            if let Some(cell) = ctx.ic_cell(slot) {
                cell.record(ap_codegen_native::feedback::TypeTag::of(&v), None);
            }
            Ok(())
        }
        Err(f) => Err(flow_to_py(f)),
    }
}

fn jit_call(
    ctx: &mut ExecCtx,
    slot: u32,
    callee_slot: u32,
    arg_start: u32,
    argc: u32,
    dst_slot: u32,
) -> Result<(), PyException> {
    let callee = ctx.slots[callee_slot as usize].clone();
    // 02.05b CallIC: record the callee tag (callability feedback).
    // fused-loop leaf 18: a def-shaped callee records the `Func` MARKER
    // tag (the D5 IterVal precedent — only h_call writes it) instead of
    // the coarse `Other`; the mono-call admission probe reads the
    // (Func, _) Mono pair. Non-def callees keep the exact pre-leaf-18
    // record (TypeTag::of(&callee)).
    if let Some(cell) = ctx.ic_cell(slot) {
        let is_def_shaped = match &callee {
            ap_obj::Value::Obj(o) => {
                o.kind == ap_obj::ObjKind::Function
                    || (o.kind == ap_obj::ObjKind::BuiltinFn && o.fn_id.is_some())
            }
            _ => false,
        };
        if is_def_shaped {
            cell.record(ap_codegen_native::feedback::TypeTag::Func, None);
        } else {
            cell.record(ap_codegen_native::feedback::TypeTag::of(&callee), None);
        }
    }
    let args: Vec<Value> = ctx.args[arg_start as usize..(arg_start + argc) as usize].to_vec();
    // P09 tier-1 Stage B: the FUSED `d.get(k[, d])` dispatch — the same
    // disease the tree-walker fixed in its eval_expr Call arm (issue #39):
    // the composed route mints a FRESH BoundMethod per LoadAttr (~1.5us,
    // the documented registry-insert floor) then walks FOUR dispatch
    // levels for what is a dict probe. Once AugAssign lowering made the
    // bench's get row JIT-reachable, that floor dominated the row (13x
    // slower than the tree-walk). This arm runs the EXACT terminal the
    // composed route reaches — methods::call_method's (Dict, "get") arm,
    // `d.get(&k).unwrap_or(dv)` — with the SAME recursion accounting the
    // tree fused arm pays (one enter_call/exit_call pair, mirroring the
    // one call_value the composed route runs). Gated to the exact shapes
    // the composed route serves: a BoundMethod marker (func == None —
    // user bound methods skip the table) named "get" over a Dict
    // receiver, 1-2 positional args, no kwargs (the JIT host call has no
    // kwargs — the cfg lowering stages positional args only).
    if argc >= 1 && argc <= 2 {
        if let Value::Obj(m) = &callee {
            if m.kind == ap_obj::ObjKind::BoundMethod
                && m.name == "get"
                && m.func.lock().unwrap_or_else(|p| p.into_inner()).is_none()
            {
                if let Some(Value::Dict(d)) = m
                    .self_value
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                {
                    let interp = {
                        let h = host(ctx);
                        h.interp.clone()
                    };
                    interp.enter_call().map_err(flow_to_py)?;
                    // gh #266: the raise-carrying shared terminal — an
                    // unhashable key raises the dict-key TypeError through
                    // the JIT boundary (flow_to_py), matching the tree
                    // fused arm byte-for-byte (the raw Dict::get swallow
                    // answered the default).
                    let r = {
                        let k = &args[0];
                        let dv = args.get(1).cloned().unwrap_or(Value::None);
                        crate::methods::dict_get_terminal(&d, k, &dv).map_err(flow_to_py)?
                    };
                    interp.exit_call();
                    ctx.slots[dst_slot as usize] = r;
                    return Ok(());
                }
            }
        }
    }
    let res = {
        let h = host(ctx);
        // NOTE: the caller frame passed here is the EXECUTING function's
        // own frame; nested call frames chain through call_value's own
        // machinery, and recursion re-enters the SAME JIT dispatch arm
        // (call_function), not this helper, for callee bodies.
        crate::interp::call_value_frame_pub(&h.interp, &h.frame, &callee, &args, &[])
    };
    match res {
        Ok(v) => {
            ctx.slots[dst_slot as usize] = v;
            Ok(())
        }
        Err(crate::Flow::Raise(ev)) => {
            // gh #428: keep the raised exception's INSTANCE Value alive on
            // the ctx (ret) when one exists — a JIT'd callee's raise
            // terminator materialized the chain dunders on it, and the
            // PyException channel (class + str args) cannot carry them.
            // The dispatch's StageExc prefers a non-None ret, so the
            // staged slot (and the gh #428 staged-slot trace) then names
            // the real instance and an enclosing handler/finally raise
            // chains it byte-exactly across the frame boundary.
            if let Some(inst) = &ev.instance {
                ctx.ret = inst.clone();
            }
            Err(flow_to_py(crate::Flow::Raise(ev)))
        }
        Err(f) => Err(flow_to_py(f)),
    }
}

/// fused-loop leaf 18: the MONO-CALL fast lane (the host body behind
/// `apjit_h_call_mono`). Installed once at JIT init via
/// `set_host_call_mono`; the emitter arms that face only appear on
/// extended-route Call sites whose feedback admitted Mono(Func, _).
///
/// Per call:
///   1. Re-check the callee slot is a def-shaped function object
///      (ObjKind::Function, or BuiltinFn carrying an fn_id — the exact
///      shapes `call_value_inner_impl` routes to `call_function`). Any
///      other value (the site went polymorphic post-compile, the callee
///      slot was rebound, a `get` BoundMethod, ...) takes the BAIL arm:
///      the EXACT `jit_call` body — byte-identical to the plain face.
///   2. Record the SAME feedback tag `jit_call` records (the Func
///      marker / TypeTag::of split) — the cells stay aligned with the
///      plain route either way.
///   3. Dispatch through `enter_call` + `call_function` directly,
///      skipping the `call_value` → `call_value_inner_impl` match walk
///      and the CALLTRACE flag reads `jit_call` pays. Everything
///      observable (bind_params errors, frame/py_frames/super_stack
///      pushes, recursion accounting, tracebacks, the callee's own JIT
///      route) runs VERBATIM inside call_function — the lane is a
///      dispatch shortcut, not a semantics change.
///
/// Recursion accounting: the lane pays ONE enter_call/exit_call pair,
/// identical to call_value's wrapping (the gh #266 fused-arm precedent).
/// A recursion-limit trip raises through `enter_call`'s Flow, converted
/// by the same flow_to_py the plain route uses.
fn jit_call_mono(
    ctx: &mut ExecCtx,
    slot: u32,
    callee_slot: u32,
    arg_start: u32,
    argc: u32,
    dst_slot: u32,
) -> Result<(), PyException> {
    // 1. The per-call guard. Clone only the function OBJECT handle (one
    //    refcount bump; the plain route clones the whole Value). Any other
    //    value shape (the site went polymorphic post-compile, the callee
    //    slot was rebound, a `get` BoundMethod, ...) takes the BAIL arm:
    //    the EXACT jit_call body — byte-identical to the plain face.
    let callee_obj = match &ctx.slots[callee_slot as usize] {
        ap_obj::Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Function
                || (o.kind == ap_obj::ObjKind::BuiltinFn && o.fn_id.is_some()) =>
        {
            Some(o.clone())
        }
        _ => None,
    };
    let Some(o) = callee_obj else {
        return jit_call(ctx, slot, callee_slot, arg_start, argc, dst_slot);
    };
    // 2. The SAME feedback record the plain route makes (freshness — a
    //    poly drift flips the cell and the next compile refuses).
    if let Some(cell) = ctx.ic_cell(slot) {
        cell.record(ap_codegen_native::feedback::TypeTag::Func, None);
    }
    let args: Vec<Value> = ctx.args[arg_start as usize..(arg_start + argc) as usize].to_vec();
    // 3. The direct dispatch (call_value's enter/exit wrapper + the
    //    inner_impl match walk, inline). The `caller` frame argument is
    //    only read by routes the Function arm never reaches (builtins'
    //    error contexts ride the callee frame); the Function arm's
    //    call_function takes no caller. call_value's caller param exists
    //    for non-Function dispatch arms only — call_function itself never
    //    touches one (its own frame IS the callee frame).
    let (interp, _caller) = {
        let h = host(ctx);
        (h.interp.clone(), h.frame.clone())
    };
    let res = {
        interp.enter_call().map_err(flow_to_py)?;
        let r = crate::interp::call_function(&interp, &o, &args, &[]);
        interp.exit_call();
        r
    };
    match res {
        Ok(v) => {
            ctx.slots[dst_slot as usize] = v;
            Ok(())
        }
        Err(crate::Flow::Raise(ev)) => {
            // gh #428: keep the raised exception's INSTANCE Value alive on
            // the ctx (ret) when one exists — a JIT'd callee's raise
            // terminator materialized the chain dunders on it, and the
            // PyException channel (class + str args) cannot carry them.
            // The dispatch's StageExc prefers a non-None ret, so the
            // staged slot (and the gh #428 staged-slot trace) then names
            // the real instance and an enclosing handler/finally raise
            // chains it byte-exactly across the frame boundary.
            if let Some(inst) = &ev.instance {
                ctx.ret = inst.clone();
            }
            Err(flow_to_py(crate::Flow::Raise(ev)))
        }
        Err(f) => Err(flow_to_py(f)),
    }
}

fn jit_load_attr(
    ctx: &mut ExecCtx,
    slot: u32,
    obj_slot: u32,
    name_idx: u32,
    dst_slot: u32,
) -> Result<(), PyException> {
    let obj = ctx.slots[obj_slot as usize].clone();
    let name = host(ctx).names[name_idx as usize].clone();
    let res = attr_get_public(&host(ctx).interp, &obj, &name);
    match res {
        Ok(Some(v)) => {
            ctx.slots[dst_slot as usize] = v;
            // 02.05b AttrIC: record (receiver tag) at this site.
            if let Some(cell) = ctx.ic_cell(slot) {
                cell.record(ap_codegen_native::feedback::TypeTag::of(&obj), None);
            }
            Ok(())
        }
        Ok(None) => {
            // The tree-walker's AttributeError text shape (interp.rs
            // Expr::Attribute arm's ok_or_else).
            let msg = format!(
                "'{}' object has no attribute '{}'{}",
                crate::classes::display_type_name(&obj),
                name,
                ""
            );
            Err(PyException::new("AttributeError", msg))
        }
        Err(f) => Err(flow_to_py(f)),
    }
}

fn jit_store_attr(
    ctx: &mut ExecCtx,
    obj_slot: u32,
    name_idx: u32,
    v_slot: u32,
) -> Result<(), PyException> {
    let obj = ctx.slots[obj_slot as usize].clone();
    let v = ctx.slots[v_slot as usize].clone();
    let name = host(ctx).names[name_idx as usize].clone();
    let res = crate::classes::attr_set_protocol(&host(ctx).interp, &obj, &name, v);
    res.map_err(flow_to_py)
}

fn host_callbacks() -> HostCallbacks {
    HostCallbacks {
        load_global: jit_lookup_global,
        store_global: jit_store_global,
        call: jit_call,
        load_attr: jit_load_attr,
        store_attr: jit_store_attr,
    }
}

/// gh #359: global-declared store — run the tree-walker's exact store_name
/// chain against the EXECUTING function's frame. The cfg stage emits this
/// only for names the body declared `global`, so store_name's
/// declared-globals arm routes the value into frame.globals at the store
/// point (byte-identical with the tree-walker; the fn-exit slot sync's
/// re-store of the same value is a no-op).
fn jit_store_global(ctx: &mut ExecCtx, name_idx: u32, v_slot: u32) -> Result<(), PyException> {
    let name = host(ctx).names[name_idx as usize].clone();
    let v = ctx.slots[v_slot as usize].clone();
    let h = host(ctx);
    let interp = h.interp.clone();
    let frame = h.frame.clone();
    let reg = crate::interp::current_registry_pub();
    crate::interp::store_name(&interp, &frame, &name, v, &reg).map_err(flow_to_py)
}

// ===========================================================================
// Slot bridging — JIT flat slots ↔ frame locals/cells
// ===========================================================================

/// The function's bridged slot names in compile-assigned order.
///
/// OFF-BY-ONE BRIDGE (02.05a): Func::new pre-bumps num_locals to
/// num_params WITHOUT registering the param names, so the lowerer's
/// self.local("p") assigns the FIRST param name to LocalId(num_params) —
/// slots [0..num_params) are dead and params live at
/// [num_params .. num_params + n_params) in source order. The bridge
/// mirrors exactly that.
///
/// 02.05c: body locals (slots beyond the params) now carry REAL names
/// (cfg::Func::local_names) — the bridge must include them or
/// store_slots_into_frame drops every non-param binding (the `global X;
/// X = v` corpus divergences). `func` is the lowered cfg (available at
/// the call site from the JitEntry's compile); None when the caller
/// lacks it (never, post-02.05c — kept Option for warm ordering).
fn slot_names_for(entry: &FnEntry, body_locals: &[String]) -> Vec<String> {
    let num_params = entry.def.params.len();
    let mut names: Vec<String> = vec![String::new(); num_params];
    names.extend(entry.def.params.iter().map(|p| p.name.clone()));
    // Body locals: the cfg's local_names beyond the (dead + params)
    // prefix — the authoritative name-per-slot record for slots the body
    // assigns (02.05c; without these, store_slots_into_frame dropped
    // every non-param binding — the `global X; X = v` divergences).
    for name in body_locals.iter().skip(names.len()) {
        names.push(name.clone());
    }
    names
}

/// Sync frame locals/cells INTO the JIT slot array (call entry). Unbound
/// slots read as None (the cfg ABI's NULL-if-unbound convention).
fn load_slots_into_ctx(ctx: &mut ExecCtx, frame: &Frame, names: &[String]) {
    for (i, name) in names.iter().enumerate() {
        if name.is_empty() {
            continue; // dead pre-bumped slot (Func::new off-by-one, 02.05a)
        }
        let v = match frame.locals.borrow().get(name) {
            Some(Loc::Slot(s)) => s.borrow().clone(),
            Some(Loc::CellSlot(cell)) => cell.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            None => None,
        };
        ctx.slots[i] = v.unwrap_or(Value::None);
    }
}

/// Sync the JIT slot array back INTO the frame (call exit — success AND
/// exception unwind; except blocks observe partially-updated locals).
///
/// 02.05a-residual (this leaf): the sync is REAL now, routed through the
/// tree-walker's exact `store_name` semantics per slot name. The 02.05a
/// revision shipped this as a disabled no-op (`let _ = (frame, names,
/// ctx)` — timeboxed), which made any tier-routed body that binds a
/// non-param local diverge from the tree-walker the moment a caller (or a
/// nested def) observed the frame. The bridge writes each named slot back
/// through `store_name`'s own chain — declared-global → frame global,
/// declared-nonlocal / my-cell → the shared cell, everything else → the
/// frame's local map — so the observable post-call frame state matches the
/// tree-walker's by construction. Unbound JIT slots (dead pre-bumped
/// params, never-assigned temps) are skipped: the cfg ABI models
/// unbound-as-None and store_name(None) would fabricate a binding the
/// tree-walker never makes.
fn store_slots_into_frame(frame: &Frame, names: &[String], ctx: &ExecCtx, frame_rc: &Arc<Frame>) {
    let interp = crate::interp::current_interp_for_bindings_pub();
    let reg = crate::interp::current_registry_pub();
    for (i, name) in names.iter().enumerate() {
        if name.is_empty() {
            continue; // dead pre-bumped slot (Func::new off-by-one, 02.05a)
        }
        // Skip NEVER-ASSIGNED slots: the JIT models unbound as None, but
        // the tree-walker leaves the name out of the frame entirely (a
        // later read must stay NameError/UnboundLocalError, not None).
        // Distinguishing "assigned None" from "never assigned" needs a
        // write marker; the cheap conservative rule is: only propagate a
        // None when the frame ALREADY has a binding for the name (an
        // overwrite of an existing param/local), and skip None entirely
        // when it doesn't.
        let v = ctx.slots[i].clone();
        if matches!(v, Value::None) && !frame.has_binding(name) {
            continue;
        }
        // The tree-walker's exact store chain (declared global → globals;
        // nonlocal/cell → the cell; else the local map). Errors are
        // impossible on these shapes (no class-ns frame ever reaches the
        // JIT hook), so a failure is a bridge bug: surface loudly.
        if let Err(f) = crate::interp::store_name(&interp, frame_rc, name, v, &reg) {
            let why = match f {
                crate::Flow::Raise(ev) => format!("raise {}: {:?}", ev.class, ev.args),
                crate::Flow::Return(_) => "Return flow".to_string(),
                crate::Flow::Break => "Break flow".to_string(),
                crate::Flow::Continue => "Continue flow".to_string(),
                crate::Flow::Next => "Next flow".to_string(),
                crate::Flow::YieldBack(_) => "YieldBack flow".to_string(),
            };
            eprintln!(
                "[TIER] slot sync-back store_name({name}) failed: {why} — \
                 jit_hook bridge bug, refusing to swallow"
            );
        }
    }
}

// ===========================================================================
// Compile + execute (the dispatch arm's callee)
// ===========================================================================

/// Warm-pass compile: populate the compile cache / fallback table WITHOUT
/// executing anything.
///
/// 02.05c gate fix (latent 02.05a bug exposed when the h_call arity fix
/// first let bodies with calls actually compile): the warm pass used to
/// call `jit_call_body`, which RUNS the compiled body — its "NO execution
/// happens here" comment was only true while every call-containing body
/// failed baseline compile and the warm pass was a no-op. A module whose
/// top-level code short-circuits a call (`0 and side()`) printed side
/// effects during warm before main even ran. Warm now goes through the
/// same cache slot call_function will hit, but via this execute-free path.
fn warm_compile_only(entry: &FnEntry) {
    let fn_id = Arc::as_ptr(&entry.def) as usize;
    JIT_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        let _ = cache.entry(fn_id).or_insert_with(|| {
            let r = compile_for(entry).map(Arc::new);
            if r.is_some() {
                JIT_COMPILES.fetch_add(1, Ordering::Relaxed);
            } else {
                JIT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
            }
            r
        });
    });
}

/// Route one function body through the JIT baseline.
///
/// Ok(None) = fallback-table hit (cfg lowering unsupported for this
/// body); caller uses the tree-walker. Some(v) = the JIT'd body's return
/// value. Err(Flow::Raise(..)) = the JIT'd body raised.
pub fn jit_call_body(
    interp: &Arc<Interpreter>,
    entry: &FnEntry,
    frame: &Arc<Frame>,
) -> Result<Option<Value>, crate::Flow> {
    // Cache identity: the FnEntry's def Arc pointer (stable per registered
    // function; G4 dedupe guarantees one entry per code object).
    let fn_id = Arc::as_ptr(&entry.def) as usize;

    let cached = JIT_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        cache
            .entry(fn_id)
            .or_insert_with(|| {
                // First (and only) lowering attempt for this body: count the
                // outcome so the exercise report distinguishes a real JIT
                // route from a silent all-fallback run.
                let r = compile_for(entry).map(Arc::new);
                if r.is_some() {
                    JIT_COMPILES.fetch_add(1, Ordering::Relaxed);
                } else {
                    JIT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
                }
                r
            })
            .clone()
    });

    if tier_debug() {
        let tag = if cached.is_some() {
            "compiled"
        } else {
            "FALLBACK"
        };
        eprintln!("[TIER] fn {} {tag}", entry.def.name);
    }

    let Some(je) = cached else {
        return Ok(None); // fallback table
    };
    JIT_EXECS.fetch_add(1, Ordering::Relaxed);

    // 02.05e tier-up probe (background driver; replaces 02.05c's
    // synchronous compile-at-the-boundary): when no tier-1 fast path is
    // installed yet and the body is not permanently disabled, first POLL
    // for a finished background compile (install on hit), else — if the
    // driver's state says this body was never enqueued — snapshot the
    // feedback cells ON THIS THREAD (pon snapshot discipline) and enqueue.
    // The caller never blocks on a compile (except APX_SYNC_TIERUP=1
    // debug mode, which keeps the 02.05c inline shape for differential
    // debugging). Failure disables permanently (pon
    // failed-tier-up-disables, owned by the driver's state machine).
    //
    // 02.05d thrash backoff: the probe consults the per-function deopt
    // state FIRST — a Deferred function waits out `threshold << epoch`
    // calls (deopt::tier_up_allowed with this body's lifetime exec
    // counter as the progress signal) and a Disabled one never tiers up
    // again.
    let fn_key = fn_id as u64;
    if je.tier1_fast.get().is_null()
        && !je.tier1_failed.get()
        && ap_codegen_native::deopt::tier_up_allowed(fn_key, jit_execs_now())
    {
        tier_up_step(fn_id, entry, &je);
    }
    // 02.05f: drain finished OSR-entry compiles (the same poll-to-install
    // discipline the tier-1 path uses — the back-edge poll in tier-0 code
    // only consults OSR_ENTRIES, never the driver, so installs land here
    // at call boundaries; the header's own NEXT back-edge crossing
    // transfers).
    osr_poll_installs();
    let tier1_fast = je.tier1_fast.get();
    if call_plan_enabled() {
        if std::env::var("APX_CALLDBG").is_ok() {
            let st = ap_codegen_native::deopt::deopt_stats(fn_key);
            eprintln!(
                "[DISPATCH-DBG] fast_null={} failed={} deopt={:?}",
                tier1_fast.is_null(),
                je.tier1_failed.get(),
                st
            );
        }
    } else if std::env::var("APX_CALLDBG").is_ok() {
        let st = ap_codegen_native::deopt::deopt_stats(fn_key);
        eprintln!(
            "[DISPATCH-DBG] fast_null={} failed={} deopt={:?}",
            tier1_fast.is_null(),
            je.tier1_failed.get(),
            st
        );
    }

    // JIT-CALLSITE-SEAM feasibility spike (APX_CALL_PLAN=1): the precomputed
    // call-plan name table (one Arc refcount bump per call; the plain route
    // pays a Vec<String> rebuild with one heap alloc per name). Kill switch
    // OFF (default) → the plain per-call `slot_names_for` rebuild verbatim —
    // byte-identical to the pre-spike route by construction.
    let names_arc;
    let names_owned;
    let names: &[String] = if call_plan_enabled() {
        let mut slot = je.call_plan_names.borrow_mut();
        if slot.is_none() {
            *slot = Some(std::sync::Arc::new(slot_names_for(entry, &je.local_names)));
        }
        names_arc = slot.as_ref().expect("just built").clone();
        names_arc.as_slice()
    } else {
        names_owned = Some(slot_names_for(entry, &je.local_names));
        names_owned.as_ref().expect("just built")
    };
    let mut host_state = Box::new(HostState {
        interp: interp.clone(),
        frame: frame.clone(),
        names: je.jit.name_table.clone(),
    });
    let hptr: *mut HostState = &mut *host_state;

    let mut ctx = ExecCtx::new(je.num_slots as usize, host_callbacks());
    ctx.host_data = hptr as *mut u8;
    ctx.names = je.jit.name_table.clone();
    // 02.05b: park the compiled feedback cells (slot id == index) so the
    // recording helpers can reach them. The JitFunc owns the cells; the
    // ctx borrow cannot outlive jit_call_body.
    ctx.ic_base = je.jit.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = je.jit.feedback_cells.len() as u32;
    load_slots_into_ctx(&mut ctx, frame, &names);

    // 02.05g root-shim seam: capture this host frame as the fp-chain walk
    // start for the duration of the JIT call. The collector (ap-gc
    // rootscan feed) walks the native chain from HERE when a GC fires
    // inside the JIT'd body; the ExecCtx slot array (`ctx`) is a local of
    // THIS frame, so the walk must be able to name it. Cleared on every
    // exit path below — a stale capture would dangle.
    // SAFETY: `caller_frame_pointer()` reads this function's own fp; the
    // frame stays live across `je.jit.call` (all exits clear before
    // returning).
    unsafe { ap_gc::set_capture_point(ap_gc::caller_frame_pointer()) };
    // Audit 2026-11-28 finding 7: a panic inside je.jit.call_status / call_fast
    // (host-callback unwind) must not leave a stale capture point for the next
    // GC fp-chain walk. This guard clears BOTH the per-thread CAPTURE_POINT and
    // the 02.09b census mirror during unwind; the explicit clears after the
    // match stay for the linear path (both clears are idempotent).
    let _capture_guard = CaptureAndMirrorGuard;
    // 02.09b P6: mirror the capture into this thread's census slot (the
    // collector reads every mutator's slot; see gcsupport::install_worker_thread).
    CAPTURE_MIRROR.with(|m| {
        if let Some(slot) = m.borrow().as_ref() {
            slot.store(ap_gc::capture_point(), std::sync::atomic::Ordering::Release);
        }
    });
    // 02.05e: run the typed fast path when an install has landed; its
    // status-2 hand-off falls back to THIS entry's own baseline twin
    // (slot-identical by the deterministic lowering — see tierup.rs).
    // One entry point, byte-identical results either way.
    //
    // 02.05d thrash backoff dispatch gate: once the pin lands (state ==
    // Disabled after DEOPT_PIN_EPOCH deferred epochs), the fast path is
    // bypassed and the boxed twin runs directly — the pon entry-pointer
    // restore analogue. Semantically free either way (the twin IS the
    // same lowering tier-0 executes), so the gate is a pure de-cost.
    // The word pointer is cached at install time (see tier_up_step), so
    // the gate is ONE relaxed load; an unpinned body skips the map.
    let fast_for_call = match (
        (!tier1_fast.is_null()).then_some(tier1_fast),
        je.deopt_word.borrow().as_ref(),
    ) {
        (Some(_), Some(w))
            if ap_codegen_native::deopt::state_byte_of(w)
                == ap_codegen_native::deopt::TierState::Disabled =>
        {
            None // pinned: run the boxed baseline (== tier-0 code)
        }
        (other, _) => other,
    };
    // hp-forloop (s031 gate): use the raw outcome. The Raised arm (status 1
    // + empty pending_exc) is the h_raise terminator's exit — ret carries
    // the raised exception INSTANCE; convert through the same interpreter
    // surface the AoT boundary uses (aot_runtime::call_body's 0206-embed
    // arm). The tier-1 fast path keeps its own call (its status contract
    // 0/2 hand-off is unchanged); the twin's outcome rides call_status.
    let call_outcome = match fast_for_call {
        // SAFETY: fast_ptr is a live finalized fast-path entry from the TierUpDriver
        // snapshot for this JitEntry, and ctx is exclusively borrowed for the call —
        // call_fast's documented contract, satisfied here.
        //
        // gh #432: the OUTCOME-faithful variant. The Ok-collapsing
        // wrapper turned the twin continuation's Raised outcome (ret
        // carries the raised exception instance) into Completed, and the
        // Completed arm below returned the INSTANCE as f()'s value — a
        // try/finally whose finally completes normally leaked
        // `IndexError(...)` as the return once the tier-1 install landed.
        Some(fast_ptr) => unsafe { tierup::call_fast_outcome(fast_ptr, &je.jit, &mut ctx) },
        // SAFETY: call_status is unsafe by contract (compiled code writes ctx slots);
        // ctx is a local exclusively borrowed for the call and the capture point was
        // set before the call arm, cleared after (see below).
        None => unsafe { je.jit.call_status(&mut ctx) },
    };
    let call_r = match &call_outcome {
        ap_codegen_native::clif::CallOutcome::Completed => Ok(()),
        ap_codegen_native::clif::CallOutcome::Raised => Ok(()), // ret = raise
        ap_codegen_native::clif::CallOutcome::Parked(e) => Err(e.clone()),
        ap_codegen_native::clif::CallOutcome::Malformed => Err(ap_obj::PyException::new(
            "SystemError",
            "JIT helper failed without parking an exception",
        )),
    };
    // 02.05c twin-start hygiene: the tier-1 hand-off parks the twin start
    // block; both call paths consume it. Reset so an independent later
    // call never inherits a stale start block.
    ctx.twin_start = 0;
    ap_gc::clear_capture_point();
    // 02.09b P6: clear the census mirror too (a stale foreign fp would make
    // the collector walk a dead frame — the per-thread CAPTURE_POINT clear
    // already happened; keep the process-visible slot in lockstep).
    CAPTURE_MIRROR.with(|m| {
        if let Some(slot) = m.borrow().as_ref() {
            slot.store(0, std::sync::atomic::Ordering::Release);
        }
    });

    // Sync locals back BEFORE mapping the result: an exception unwind
    // still leaves partially-updated locals observable to except blocks.
    store_slots_into_frame(frame, &names, &ctx, frame);
    // gh #250 part A: sync the compiled body's last-executed source line
    // into the frame (h_line_note wrote it per block; see runtime.rs).
    // The frame-exit tb entry (interp.rs call_function's Err arm) and the
    // catch-entry insert (exec_try's W112 block) both read
    // frame.last_line — without this sync they fall back to the def line
    // (JIT frames attributed to `def`). A body that never executed a
    // marked block (impossible in practice — block 0 always carries the
    // first marker when the frontend emitted one) leaves the stale value;
    // the >0 guard keeps hand-built cfgs (tests) at their old behavior.
    {
        let noted = ctx.jit_line as usize;
        if noted > 0 {
            frame.last_line.set(noted);
            frame.line_track.set(noted);
        }
    }

    match call_r {
        Ok(()) => {
            // hp-forloop (s031 gate): the Raised outcome (status 1 + empty
            // pending_exc) is the h_raise terminator's exit — ret carries
            // the raised exception INSTANCE. Convert through the same
            // interpreter surface the AoT boundary uses (aot_runtime
            // call_body's 0206-embed arm). On the COMPLETED outcome ret is
            // the return value — never converted (a normal return of a
            // user object must not become a raise; the conversion only
            // fires for CallOutcome::Raised).
            let r = std::mem::replace(&mut ctx.ret, Value::None);
            if matches!(call_outcome, ap_codegen_native::clif::CallOutcome::Raised) {
                match crate::interp::exception_value_of_instance_pub(&r) {
                    Ok(mut ev) => {
                        ev.raise_line = frame.last_line.get();
                        return Err(crate::Flow::Raise(ev));
                    }
                    Err(other) => return Err(other),
                }
            }
            Ok(Some(r))
        }
        Err(py) => {
            // gh #428: a Parked outcome may still carry the raised
            // exception's INSTANCE in ret (jit_call's Raise arm kept it
            // alive across the JIT frame boundary — the PyException
            // channel cannot carry the chain dunders). Carry it into the
            // EV so the handler binds the instance WITH its chain attrs.
            let inst = std::mem::replace(&mut ctx.ret, Value::None);
            let mut ev = rebuild(py);
            if ev.instance.is_none() && matches!(inst, Value::Obj(_)) {
                ev.instance = Some(inst);
            }
            Err(crate::Flow::Raise(ev))
        }
    }
}

/// 02.05e tier-up step (the call-boundary probe; replaces 02.05c's
/// synchronous `try_tier_up`).
///
/// Three states of the world, one cheap probe per not-yet-tier-1 call:
///
/// 1. **Poll**: a background compile may have finished since the last
///    call — `driver.poll(fn_id)` installs it (Release store of the
///    fast-path entry into the JitEntry, QUEUED→TIER1 CAS inside the
///    driver) or consumes a disable marker (compile failed / no typed
///    region → `tier1_failed`, never retried).
/// 2. **Enqueue**: the body is still Tier0 in the driver's machine and a
///    binop feedback cell reached MONO(IntI64, IntI64) — snapshot the
///    cells ON THIS THREAD (pon snapshot-at-enqueue discipline: the
///    compiler never reads live cells) and hand the driver a clone of the
///    lowered cfg (deterministic lowering, Risk-5: the compiler's slot
///    layout is identical to this entry's baseline, so the fast path's
///    guards line up with the cells already recording in flight).
/// 3. **Sync mode** (APX_SYNC_TIERUP=1 debug): keep 02.05c's inline
///    compile exactly, but route the outcome through the driver's state
///    machine so stats/failure ownership have one home in both modes.
///
/// Failure anywhere → DISABLED (never retried, pon
/// failed-tier-up-disables); tier-0 results stay byte-identical.
///
/// 02.05d: the install arms ALSO cache the function's deopt state word
/// (`deopt::word_cell(fn_key)`) on the JitEntry so the per-call dispatch
/// gate in `jit_call_body` is one relaxed load — the pinned-Disabled
/// bypass reads it; a boxed-only body has no fast path to gate.
fn tier_up_step(fn_id: usize, entry: &FnEntry, je: &Arc<JitEntry>) {
    let driver = tierup::global();
    // 1. Poll for a finished background compile (async mode only).
    if !driver.sync_mode() {
        if let Some(handle) = driver.poll(fn_id) {
            ap_codegen_native::runtime::note_tier1_install(handle.regions, &entry.def.name);
            je.tier1_fast.set(handle.fast_ptr);
            // 02.05d: cache the deopt state word so the dispatch loop
            // gates the fast path on it (pon's entry-pointer restore
            // analogue: a DISABLED function dispatches to the twin).
            let fn_key = fn_id as u64;
            *je.deopt_word.borrow_mut() = Some(ap_codegen_native::deopt::word_cell(fn_key));
            // The async compile went through compile_tier1 with this
            // fn_key, which already ran deopt::note_tier1_installed —
            // Tier1/fresh-epoch in the thrash table, matching the install.
            return;
        }
    }
    // 2. Hotness gate + enqueue (exactly-once: the driver's Tier0→Queued
    //    CAS rejects repeat enqueues while a compile is in flight).
    let snapshots: Vec<ap_codegen_native::feedback::CellSnapshot> =
        je.jit.feedback_cells.iter().map(|c| c.snapshot()).collect();
    if !ap_codegen_native::infer::has_int_hotness(&snapshots) {
        return; // not hot yet (or megamorphic) — check again next call
    }
    if driver.sync_mode() {
        // Debug mode: the 02.05c synchronous shape, driver-owned state.
        let fn_key = fn_id as u64;
        match compile_tier1(&je.cfg, &snapshots, fn_key) {
            Ok(Some(t1)) => {
                ap_codegen_native::runtime::note_tier1_install(t1.regions, &entry.def.name);
                driver.note_installed(fn_id);
                // Pin-until-retire, sync variant: the blob must outlive
                // every call through the pointer; JitEntry lives for the
                // process (the 02.05a cache is never evicted), so park
                // the Tier1Func — twin included — right here. The leak is
                // bounded per function exactly as the 02.05c cache was.
                let t1_fast_ptr = t1.fast_ptr;
                std::mem::forget(t1);
                je.tier1_fast.set(t1_fast_ptr);
                // 02.05d: cache the deopt state word (dispatch gate).
                *je.deopt_word.borrow_mut() = Some(ap_codegen_native::deopt::word_cell(fn_key));
                // compile_tier1 already ran note_tier1_installed(fn_key)
                // (Tier1, counters reset) — the thrash table is in sync.
            }
            Ok(None) => {
                // No typed region — permanently boxed (not an error).
                je.tier1_failed.set(true);
                driver.mark_disabled(fn_id);
            }
            Err(e) => {
                if tier_debug() {
                    eprintln!(
                        "[TIER1] fn {} tier-1 compile failed (disabled): {e:?}",
                        entry.def.name
                    );
                }
                je.tier1_failed.set(true);
                driver.mark_disabled(fn_id);
            }
        }
        return;
    }
    // Async enqueue: clone the cfg for the compiler thread (deterministic
    // lowering — same FnDef → identical slot layout, the Risk-5
    // discipline; the recording cells already in flight belong to THIS
    // entry's baseline and stay the twin).
    let _ = driver.request(fn_id, &entry.def.name, je.cfg.clone(), snapshots);
}

/// 02.05c's synchronous tier-up (REMOVED by 02.05e): the compile no longer
/// happens at the call boundary; see `tier_up_step` + tierup.rs.
//
// The compile-cache path (lowering + baseline only — the tier-up hand-off
// above never re-lowers; it clones the cached `cfg`).
fn compile_for(entry: &FnEntry) -> Option<JitEntry> {
    let fn_id = Arc::as_ptr(&entry.def) as usize;
    let func = match cfg::lower_fn(&entry.def) {
        Ok(f) => f,
        Err(e) => {
            if tier_debug() {
                eprintln!("[TIER] fn {} lower: {e}", entry.def.name);
            }
            return None;
        }
    };
    // Slot space: locals first (params 0..n bridged by name), then temps
    // offset above locals (clif.rs temp_slot). Highest temp id = the max
    // temp index emitted — derive from the lowering by re-walking? The
    // cfg stage does not carry a temp count on Func; the safe bound is
    // num_locals + 1 + max TempId seen in clif's emit. Rather than
    // re-walk, scan blocks for the highest TempId.
    let max_temp = func
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .map(temp_of_inst)
        .chain(
            func.blocks
                .iter()
                .filter_map(|b| b.term.as_ref().and_then(term_temp_of)),
        )
        .max()
        .map(|t| t.0 + 1)
        .unwrap_or(0) as u32;
    let num_slots = func.num_locals + max_temp;
    // 02.05f: the tier-0 baseline is compiled WITH live OSR polls (the
    // poll sites probe the host registry under this function's key; with
    // no registry entries they are one helper call + branch per
    // back-edge). Deterministic lowering otherwise — slot layout
    // identical to a compile_baseline compile (Risk-5 contract kept).
    let jit = match ap_codegen_native::clif::compile_baseline_with_osr(&func, fn_id as u64) {
        Ok(j) => j,
        Err(e) => {
            if tier_debug() {
                eprintln!("[TIER] fn {} compile: {e:?}", entry.def.name);
            }
            return None;
        }
    };
    Some(JitEntry {
        jit,
        num_slots,
        local_names: func.local_names.clone(),
        call_plan_names: std::cell::RefCell::new(None),
        tier1_fast: std::cell::Cell::new(std::ptr::null()),
        tier1_failed: std::cell::Cell::new(false),
        cfg: func,
        deopt_word: std::cell::RefCell::new(None),
    })
}

/// Highest TempId referenced by one inst (for the slot-count bound).
fn temp_of_inst(i: &cfg::Inst) -> cfg::TempId {
    use cfg::Inst;
    let pick = |ts: &[cfg::TempId]| -> cfg::TempId {
        *ts.iter().max_by_key(|t| t.0).unwrap_or(&cfg::TempId(0))
    };
    match i {
        Inst::LoadLocal(_, dst) => *dst,
        Inst::StoreLocal(src, _) => *src,
        Inst::Const(_, dst)
        | Inst::LoadGlobal(_, dst)
        | Inst::UnaryOp(_, _, dst)
        | Inst::LoadAttr(_, _, dst)
        | Inst::Subscript(_, _, dst)
        | Inst::Truthy(_, dst) => *dst,
        Inst::BinOp(_, a, b, dst) | Inst::Compare(_, a, b, dst) => pick(&[*a, *b, *dst]),
        Inst::Call(f, args, dst) => {
            let mut m = *dst;
            for t in args.iter().chain(std::iter::once(f)) {
                if t.0 > m.0 {
                    m = *t;
                }
            }
            m
        }
        Inst::StoreAttr(_, _, v) => *v,
        Inst::MatchExc(_, _, dst) => *dst,
        Inst::StageExc(dst) => *dst,
        Inst::Print(v) => *v,
        _ => cfg::TempId(0),
    }
}

fn term_temp_of(t: &cfg::Terminator) -> Option<cfg::TempId> {
    match t {
        cfg::Terminator::Branch(c, _, _) => Some(*c),
        cfg::Terminator::Return(v) | cfg::Terminator::Raise(v, _) => Some(*v),
        cfg::Terminator::Suspend(v, _, _) => Some(*v),
        _ => None,
    }
}

/// Return the frame's cell binding (documented seam where free-cell sync
/// extends beyond params).
#[allow(dead_code)]
fn _cell_slot_of(frame: &Frame, name: &str) -> Option<CellSlot> {
    frame
        .my_cells
        .get(name)
        .cloned()
        .or_else(|| frame.free_cells.get(name).cloned())
}

// ===========================================================================
// 02.05a-residual: eager warm pass
//
// WHY THIS EXISTS: the dispatch arm lives in call_function (interp.rs: the
// ObjKind::Function route), so a body only reaches jit_call_body when its
// function is CALLED at least once. The 16 transparency probes keep every
// module-level def hot, so measured runs DID route bodies — but a run whose
// only def is never called (or whose calls all happen through paths the
// arm doesn't see) reported execs=0 and looked like a silent fallback. The
// warm pass decouples PROOF from CALL PATTERNS: after the registry is
// published (exec_module's init seam), every module-level FnDef body is
// lowered+compiled once (populating the fallback table / compile cache up
// front), so [TIER-STATS] shows compiles+fallbacks for ALL module defs and
// execs counts real jit_call_body executions. The per-body compile-attempt
// idempotence is untouched: the cache key is the def Arc pointer, and the
// warm pass uses the SAME cache slot call_function will hit.
// ===========================================================================

/// Lower + attempt-compile every module-level function body once (warm the
/// compile cache / fallback table). Called from run_module's init seam with
/// the freshly-built module; zero per-call overhead afterwards.
pub fn warm_module_defs(module: &ap_ir::Module) {
    if !tier_mode().jit_enabled() {
        return; // tier 0: the seam is off; nothing to warm, nothing to count
    }
    let interp = crate::interp::current_interp_for_bindings_pub();
    let reg = crate::interp::current_registry_pub();
    for item in &module.items {
        if let ap_ir::Item::FnDef(f) = item {
            // Same id resolution the def-binding pass uses (by_path, exact
            // name); a decorated def defers to Stmt::LocalDef and lands in
            // the nested table with the SAME id space, so a miss here is
            // benign (its warm happens via the cache on first call).
            let Some(id) = reg.by_path_lookup(&f.name) else {
                continue;
            };
            let Some(entry) = reg.entry(id) else {
                continue;
            };
            // Dummy frame: the warm pass only exercises lower+compile (the
            // or_insert_with arm); NO execution happens here, so the frame
            // is never dereferenced. jit_call_body's execs counter must
            // stay call-driven — warm deliberately does not run the body.
            let frame = Arc::new(Frame::new_module(interp.globals.clone()));
            let _ = frame; // compile-only: the frame is never executed against
            if tier_debug() {
                // TEMP residual-diag: why did this body not reach a verdict?
                match cfg::lower_fn(&entry.def) {
                    Ok(_) => eprintln!("[TIER-WARM] fn {} lowerable", entry.def.name),
                    Err(e) => eprintln!("[TIER-WARM] fn {} lower-reject: {e}", entry.def.name),
                }
            }
            warm_compile_only(&entry);
        }
    }
}

// PERF-R3: the staticlib keep table — the AOT program object references
// the raw-list-cursor helper faces BY SYMBOL (the emitter's helper
// table); without a Rust-side reference the linker's section GC drops
// their objects from the CRT staticlib (the _KEEP_PANIC precedent).
#[used]
pub static RAWITER_KEEP: (
    unsafe extern "C" fn(&mut ap_codegen_native::runtime::ExecCtx, u32, *mut u64, *mut u64) -> i32,
    unsafe extern "C" fn(u64, u64, *mut u64) -> i64,
    unsafe extern "C" fn(&mut ap_codegen_native::runtime::ExecCtx, u32, i64) -> i32,
    unsafe extern "C" fn(&mut ap_codegen_native::runtime::ExecCtx, u32) -> i32,
    unsafe extern "C" fn(&mut ap_codegen_native::runtime::ExecCtx, u32) -> i32,
    unsafe extern "C" fn(
        &mut ap_codegen_native::runtime::ExecCtx,
        u32,
        *mut u64,
        *mut u64,
        *mut u64,
        *mut u64,
        *mut u64,
    ) -> i32,
    unsafe extern "C" fn(&mut ap_codegen_native::runtime::ExecCtx, u32) -> i32,
) = (
    ap_codegen_native::runtime::h_list_cursor_open,
    ap_codegen_native::runtime::h_list_cursor_elem,
    ap_codegen_native::runtime::h_rawiter_store,
    ap_codegen_native::runtime::h_store_none,
    ap_codegen_native::runtime::h_store_bool_true,
    // PERF-R5: the dict-descriptor probe family (the p09 getitem shape).
    ap_codegen_native::runtime::h_dict_desc_open,
    ap_codegen_native::runtime::h_dict_desc_pin,
);
