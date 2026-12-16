# Fast-path 03-rollout composition matrix — design / execution brief (PREP leaf)

Read-only prep for `plans/fast-path/03-rollout/01-adaptive-toggle.md` (the USER-GATE default flip). Owns no Rust source, no gate, no plan file. Evidence from tree `2c2648b`; every claim has a `file:line` citation. Nothing benchmarked this session — runtimes are **estimates from existing probe sizes**, not measurements.
Key finding: the composition the plan asks for ("bytecode fn calling tier-1 fn calling bytecode fn", `01-adaptive-toggle.md:25-27`) is **not reachable on this tree**. Tier mode is one thread-local `TIER_MODE` (`jit_hook.rs:81-84`); the bytecode arm is checked *before* the JIT arm (`interp.rs:9993` vs `:10005`), so a run is uniformly tree0, bytecode, or adaptive. Mixed nesting needs a per-function dispatch seam that does not exist yet (§2/§5).

## 1. Current tier switch reality

`TierMode { Tree, Jit, Adaptive, Bytecode }` — `jit_hook.rs:47-64`. `Jit` and `Adaptive` are **not distinct**: `parse_tier` maps both `"jit"` and `"adaptive"` to `TierMode::Adaptive` (`jit_hook.rs:302`); only `Bytecode` selects the flat interpreter (`bytecode_enabled()`, `jit_hook.rs:72-79`).

| knob | accepted values | resolution site |
|---|---|---|
| `--tier` (`ap-run-eval`) | `0`, `adaptive`, `jit`, `bytecode`; else `exit(2)` | `ap_run_eval.rs:41-50`, forwarded on interpreter thread `:80-85` |
| `--tier` (`antipythony`) | `0`, `bytecode` **only**; `adaptive`/`jit` rejected | `ap-cli/src/main.rs:82-89`, forwarded `:500-504` |
| `--tier` (`ap-conform`) | `0`, `adaptive`, `bytecode` | `ap-conform/src/main.rs:118-120` |
| `APX_TIER` env | same `parse_tier`; fallback only | `jit_hook.rs:139-143` |
| no flag/env | **Tree** (default) | `jit_hook.rs:83-84`, `:143` |

Precedence: flag → `APX_TIER` → Tree (`jit_hook.rs:135-145`). The flag rides a one-shot thread-local cell (`lib.rs:101-117`) consumed by `run_module` (`interp.rs:153-155`); setting it on the *main* thread is a silent no-op — bins set it inside the 256 MB interpreter thread (`ap_run_eval.rs:61-85`).
**Dispatch order in `call_function` (`interp.rs:9984-10019`)**: AOT manifest (`:9986`) → bytecode (`:9993`) → JIT/adaptive (`:10005`) → tree-walk (`:10017`). Bytecode and JIT are mutually exclusive per run; AOT wins over both.
There is **no `APX_TIERUP_OFF` knob** (grep across `crates/` = 0 hits). Tier-up is reached *only* inside `jit_call_body` (`jit_hook.rs:968-973`), gated by `has_int_hotness` (`:1170-1173`) and deopt backoff (`:962-966`). "Tierup off" = a non-JIT mode, or an adaptive body that never mono-types as `(IntI64, IntI64)` (string baseline twins, `docs/tier1-bench.md:26-27`, `:60-66`).

| fallback / diagnostic | effect | citation |
|---|---|---|
| lowerer rejects a shape | whole fn → `FallbackToTreeWalk` (fn granularity); unsupported list at `:19-21` | `ap-bytecode/src/lower.rs:5-7`, `:48-54` |
| generator body | bytecode arm declines (`Ok(None)`) → tree-walk | `bytecode_interp.rs:143-148`; `interp.rs:9999-10003` |
| cfg lowering rejects (JIT) | fallback table → tree-walk, byte-identical | `jit_hook.rs:1225-1269`; `interp.rs:10011-10015` |
| builtin `Call(local-Name)` feeding BinOp in `while` | Cranelift verify failure → transparent JIT fallback | `docs/tier1-bench.md:68-81` |
| float binops | never pass `has_int_hotness`; baseline twin only | `docs/tier1-bench.md:82-85` |
| `APX_BP_DEBUG=1` | lowerer fallback WARN | `lower.rs:34`, `master.md:108` |
| `APX_TIER_DEBUG=1` | per-fn compiled/FALLBACK + OSR refusal logging | `jit_hook.rs:473-477`, `:939-944`, `:406-413` |
| `APX_TIER_STATS=1` | `[TIER-STATS]`, `[TIERUP-STATS]`, `[OSR-STATS]`, `[BC-STATS]` | `jit_hook.rs:510-543`, `bytecode_interp.rs:116-126` |
| `APX_TIER1_STATS=1` / `APX_OSR_STATS=1` | tier-1 install / OSR transfer lines | `runtime.rs:954`, `runtime.rs:882` |
| `APX_SYNC_TIERUP=1` | inline tier-up debug path | `tierup.rs:377`, `:418`; `jit_hook.rs:1139` |
| `APX_OSR_OFF=1` | OSR poll returns null (not tier-1) | `jit_hook.rs:360-368` |
| `APX_CALLDBG` set | `[DISPATCH-DBG]` (env-gated vs pipe deadlock) | `jit_hook.rs:981-989`, `tierup.rs:231` |
| `APX_GC_THRESHOLD=<n>` | `set_threshold(n,10,10)` — GC pressure knob | `gcsupport.rs:1809-1812` |
| `AP_MAX_RSS_GB` | RSS self-guard override | `ap_run_eval.rs:36-38` |

## 2. Composition matrix

Axes: **tier mode** (tree0 | bytecode | adaptive | jit) × **tierup** (ON|OFF) × **threads** (1|4) × **GC** (none|moderate). `jit` aliases `adaptive` (`jit_hook.rs:302`) — listed for completeness, **not a distinct composition**. ON = adaptive with an int-hot body so the driver installs tier-1; OFF = non-JIT mode, or adaptive that never passes `has_int_hotness`. Moderate GC = `APX_GC_THRESHOLD=40` + weakref/finalizer probe (§3C).
Every PASS = stdout + stderr + rc byte-exact vs CPython 3.14, **and** the exercise assertion: bytecode cells need `[BC-STATS] execs>0` (`bytecode_interp.rs:105-111`); adaptive-ON need `[TIER-STATS] execs>0` and `[TIERUP-STATS] tier1>0` (`jit_hook.rs:491-497`, `tierup.rs:803`). A mode that silently tree-walks would otherwise pass every byte compare.

**tree0** (control; tierup degenerate — no JIT route):

| tierup | threads | GC | meaningful | probe | PASS | est. runtime |
|---|---|---|---|---|---|---|
| OFF | 1 | none | YES — reference | `fix_bytecode.py` tree leg; `t1_001..017 --tier 0` | byte-exact | ~5-20 s |
| OFF | 1 | moderate | YES | `gc001..020 --tier 0` + `APX_GC_THRESHOLD=40` | byte-exact | ~10-30 s |
| OFF | 4 | none | YES | `T101..T133 --tier 0` | byte-exact | ~30-120 s |
| OFF | 4 | moderate | YES | `T130 + gc004` under `--tier 0` | byte-exact | ~30-90 s |
| ON | * | * | **NO** — redundant | n/a | n/a | n/a |

**bytecode** (tierup degenerate — arms mutually exclusive, `interp.rs:9993` first):

| tierup | threads | GC | meaningful | probe | PASS | est. runtime |
|---|---|---|---|---|---|---|
| OFF | 1 | none | YES — primary new tier | `fix_bytecode.py --other <fresh-bin>`, 13/13 three-way | byte-exact + `BC-STATS execs>0` | ~20-60 s |
| OFF | 1 | moderate | YES | `gc001..020` + weakref/finalizer under `APX_TIER=bytecode` | byte-exact + execs>0 | ~10-40 s |
| OFF | 4 | none | YES | `T101,T104,T121,T130..T133` under `APX_TIER=bytecode` | byte-exact + execs>0 | ~30-120 s |
| OFF | 4 | moderate | YES | §3B + §3C under `APX_TIER=bytecode` | byte-exact + execs>0 | ~30-90 s |
| ON | * | * | **NO / BLOCKED** — no bytecode↔tier-1 nesting; exact gap of `01-adaptive-toggle.md:25-27` | §3A under both modes (byte-compare, NOT a mixed stack) | byte-exact per mode; mixed cannot be exercised | ~5-20 s |

**adaptive == jit** (the real composition; 4 meaningful + 4 controls):

| tierup | threads | GC | meaningful | probe | PASS | est. runtime |
|---|---|---|---|---|---|---|
| ON | 1 | none | YES | `t1_001..017 --tier adaptive`; `bench_a1/a2` | byte-exact + tier1>0 + 2.07x floor | ~1-3 min |
| ON | 1 | moderate | YES | `gc014/015/004` + §3C under adaptive | byte-exact + tier1>0 | ~20-60 s |
| ON | 4 | none | YES — key race | `T121,T130,T131,T132` + `tierup_race_stress` 100/100 | byte-exact + tier1>0 | ~1-4 min |
| ON | 4 | moderate | YES — flip blocker | §3B + §3C under `--tier adaptive`, `APX_GC_THRESHOLD=40` | byte-exact + tier1>0 | ~1-3 min |
| OFF | 1 | none | YES — control | `bench_b1/b2` (baseline twin, no typed region) | byte-exact, execs>0, tier1=0 | ~10-30 s |
| OFF | 4 | none | YES — control | §3B, string-only bodies | byte-exact | ~30-90 s |
| OFF | 1/4 | moderate | YES — control | GC probes, string-only bodies | byte-exact | ~20-60 s |
| `jit` alias | * | * | **NO** | identical to adaptive by `parse_tier` | n/a | n/a |

Conclusion: **20 of 32 cells meaningful** (8 degenerate/alias). Flip blocker = `adaptive × ON × 4 × moderate`; capability blocker = empty `bytecode × ON` (§5 step 1).

## 3. Probe shapes

Reuse existing probes (do not author gates here): tier-1 transparency `tests/corpus/tier1-transparency/t1_001..t1_017.py` + `.expected/` (`t1_005_generator_send_types.py`, `t1_016_deep_call_chain_500.py`, `t1_017_thrash_backoff_disable.py`); bench `tests/bench/tier1/bench_{a1_int_sum,a2_int_mul,b1_str_len,b2_str_concat}.py`; GC `tests/corpus/gc/gc001..gc020.py` (`gc004_weakref_callback_on_collect.py`, `gc014_finalizers_once_stress.py`, `gc015_weakref_finalize_api.py`); threads `tests/corpus/threading/T101..T133.py` (`T121-scaling-parallel-cpu.py`, `T130-concurrent-gen-pull.py`, `T131-parallel-distinct-gens.py`, `T132-genexp-concurrent.py`); three-way differential `tests/bench/primitive/fix_bytecode.py` (tree/bytecode/CPython, asserts `BC-STATS execs>0`; needs **fresh** binary via `--other`, §4).

**A. bytecode fn → tier-1 fn → bytecode fn.** True mixed composition unreachable (§2). Proxy — same mode throughout; compare `--tier bytecode` vs `--tier adaptive` bytes:

```python
def inner(n):                 # lowerer-clean: int loop
    s = 0
    for i in range(n):
        s = s + i * 3
    return s
def mid(n):                   # would-be tier-1 body
    return inner(n)
def outer(n):                 # bytecode-dispatched caller
    return mid(n) + inner(2)
for _ in range(30):
    outer(2000)               # warm: tierup needs ~30 calls (tier1-bench.md:18-20)
print(outer(2000))
```
If adaptive == bytecode == CPython bytes and `[TIER-STATS]` shows tier1 on `mid`/`inner`, the *uniform* stack is proven. Genuine mixed stack needs a per-function mode override — a prerequisite, not a probe fix.

**B. Generator under threads** (`T130` shape, 4 threads; deterministic via `Barrier` + sorted output, no sleeps):

```python
import threading
def g():
    for i in range(3):
        v = 0
        for j in range(200000):
            v = (v + j) % 997
        yield v
it = g(); next(it)
bar = threading.Barrier(4); out = []; lock = threading.Lock()
def pull():
    bar.wait()
    try:
        with lock: out.append(("v", next(it)))
    except ValueError as e:
        with lock: out.append(("e", type(e).__name__))
ts = [threading.Thread(target=pull) for _ in range(4)]
[t.start() for t in ts]; [t.join() for t in ts]
print(sorted(out, key=str))
```

**C. GC pressure, weakrefs/finalizers** (run with `APX_GC_THRESHOLD=40`; generators stay tree-walk by design, `master.md:105`):

```python
import gc, weakref
class T:
    def __del__(self): pass
seen = []
def cb(w): seen.append("dead")
for i in range(4000):
    o = T()
    seen.append(bool(weakref.ref(o, cb)))
    if i % 50 == 0: gc.collect()
print(len(seen), sum(seen))
```

## 4. Hazards / false-result avoidance

1. **Stale binary fingerprints** (highest risk). Trunk target dirs go stale-fingerprint after merges: cargo prints "Finished" without relinking (`HANDOFF-FAST-PATH.md:37-43`; AGENTS.md GOTCHA). Build into a **fresh `CARGO_TARGET_DIR`**, verify binary mtime, pass `--other <fresh-bin>` to `fix_bytecode.py` (guard at commit `72eac3e`). Never report green on a months-old `target/release/*`.
2. **Module `__getattr__` self-deadlock**. PEP 562 path snapshots module-ns values and drops the guard before calling `__getattr__`; holding it re-enters `module_ns.lock()` via `typing.__getattr__` → `bool | None` → `sys_modules_get` (`interp.rs:16846-16874`). A GC+typing probe under 4 threads hanging with flat RSS is this, not a tier bug.
3. **GC re-entrancy**. gcsupport clears roots/safepoints then re-adds globals/builtins (`gcsupport.rs:1800-1813`); JIT frames rooted via `set_capture_point`/`CAPTURE_MIRROR` (`jit_hook.rs:1009-1025`, cleared `:1082-1090`). Dropping the mirror clear on an exception exit dangles a foreign fp into the collector — treat any crash there as a rooting bug.
4. **DEOPT_TABLE thread-local bug (fixed)**. It *was* `thread_local!`, so the compiler thread's Tier0 word made every `h_deopt_note` a no-op and the `t1_017` thrash pin never fired; now process-global `OnceLock<Mutex<HashMap>>` (`deopt.rs:140-160`). Re-verify `t1_017` actually reaches Disabled under `APX_TIER1_STATS=1` — a "pass" with tier1 still installing is not a pin test.
5. **stderr pipe deadlock**. An unconditional per-call `eprintln` filled the pipe and deadlocked race-stress; now env-gated behind `APX_CALLDBG` (`jit_hook.rs:981-989`). Drain subprocess pipes concurrently; never enable `APX_CALLDBG` in timed runs.
6. **Nondeterminism misread as divergence**. 8/287 corpus files print pointer reprs or thread-scheduling order differing between two *tier-0* runs (`docs/tier1-bench.md:44-51`). Compare against a same-mode control before filing as a regression; use sorted-output probes (§3B).
7. **Exercise proof**. Byte equality alone cannot prove a tier ran (`jit_hook.rs:479-489`, `bytecode_interp.rs:105-111`). Always capture stats; `execs=0` is a no-test, not a PASS.

## 5. Dispatch recommendation

1. **Prerequisite / not a USER GATE** — add a per-function dispatch override so a bytecode body can call a tier-1 body (empty `bytecode × ON` cell, §2). Until then the mixed cell of `01-adaptive-toggle.md:25-27` cannot be executed; run the §3A proxy and record the gap. (Owner: implementation leaf, not this doc.)
2. **02-perf both leaves merge** (`01-inline-caches`, `02-superinstructions`) — dependency at `01-adaptive-toggle.md:10-11`, `03-rollout/orchestrator.md:3-4`. Flip is blocked until then.
3. **Run the 20 meaningful cells**: tree0 controls → bytecode → adaptive 1-thread → adaptive 4-thread → `adaptive × ON × 4 × moderate` last (flip blocker). Fresh binary each step (§4.1).
4. **Standard battery in candidate default mode**: 7 diff gates (`fix_int/json/sort/random`, `diff_b64/hex`, `fix_sha_zlib`), ap-conform values 50/50 + stdlib 48/48, `fix_bytecode` 13/13, `tier_mode_differential` 3/3, `osr_gate` 2/2, race-stress 100/100 (`master.md:11-15`, `docs/tier1-bench.md:44-47`).
5. **Closing bench** (`03-rollout/02-bench-parity.md`): no walk row below 1.0x, simple mean >= 1.5x (`master.md:120-126`).
6. **USER GATE — default flip only.** Change `TIER_MODE` initial/fallback from Tree to Bytecode-adaptive (`jit_hook.rs:83-84`, `:143`) and publish `--tier tree0` escape hatch. The *only* step needing the user's explicit decision (`HANDOFF-FAST-PATH.md:114`; `01-adaptive-toggle.md:20-23`). Keep it separately revertable; combine with no other commit.
7. **Post-flip**: write `docs/tier-model.md` (new; absent at 2c2648b), README, tracker/AGENTS.md status block.

One heavy cargo lane; `CARGO_BUILD_JOBS=4`; per-leaf `CARGO_TARGET_DIR` (AGENTS.md policy).
