# ANTIPYTHONY

Pronounced like "antipathy" (/ænˈtɪpəθi/). An intentional homophone of the
English word "antipathy", not a misspelling of it.

A Python 3.14-compatible runtime and compiler, written in Rust.

Antipythony compiles Python source to two artifacts:

1. A single static native binary (Go-style UX: `antipythony build app.py -o app`).
2. A WasmGC module (portable, sandboxed).

Design choices that define the project:

- **Tracing GC, not refcounting.** Object destruction timing is a documented
  divergence from CPython (`__del__` runs; when is not guaranteed).
- **No GIL.** Python threads map to real OS threads. LANDED 2026-11-11:
  the GIL is deleted. Scaling (2026-11-20 re-baseline, release profile,
  sized workload): 1.05x today; the per-statement line-bookkeeping
  serializer is measured (75% of the parallel leg), and lock-free
  per-frame line tracking is the filed path to ~3.9x. The historical
  3.3x figure was a debug-profile measurement.
- **Byte-exact differential conformance is the exit gate for every phase.**
  Every observable behavior is tested by running the same script under
  CPython 3.14 and under antipythony, then diffing stdout bytes, stderr
  bytes, and exit code. "Close enough" is a failure.
- **uv-based dependency resolution at build time** (Plan 04; wheel-fetch +
  purity gate landed).
- **C extensions are a staged stretch tier (Plan 10).** v1 refuses an import
  that resolves to a C extension with a compile-time error naming the
  module. Plan 10 band S1 (the CPython C-API wrapper: containers, object
  protocol, error/traceback, hard members — ~250 surfaces) has landed, and
  pydantic-core imports GREEN; the S2 buffer-protocol tier and the T5
  structural C-API delta remain.

License: Apache-2.0 WITH LLVM-exception. See `LICENSE`,
`THIRD_PARTY_NOTICES`, and `docs/attribution.md`.

## Prior art and borrowed design

**pon** (github.com/can1357/pon, Can Bölük) — antipythony's architecture
overlaps pon's substantially (ruff-pinned frontend, shared IR, Cranelift
tiered backend, differential conformance gating). Can Bölük granted this
project a full code-donor license (MIT/Apache-2.0 dual, adapt and vendor
freely with attribution) by email on 2026-10-16 — the primary evidence is
archived at `LICENSES/pon-license-grant-email.txt`, license texts in
`LICENSES/`. Current status: **designs and implementation strategies have
been studied from pon** (see `docs/pon-study-lowering.md` and
`docs/pon-study-tier1.md` — lowering shape, inline-cache/OSR/deopt
architecture); **no pon source code has been vendored into `crates/`
yet.** When adaptation lands, each derived file carries an attribution
header ("adapted from pon, Copyright Can Bölük, MIT/Apache-2.0") per
`plans/antipythony/master.md`, and pon stays cited in `docs/attribution.md`.
pon is not forked: antipythony diverges by design (WasmGC backend, MMTk
tracing GC, uv-integrated packaging, dual-backend IR contract).

Other cited sources (full detail in `docs/attribution.md` and
`LICENSES/`): monty (MIT) — ap-obj adaptation donor; ruff (MIT) — parser;
Cranelift/wasmtime; MMTk; CPython stdlib vendored files (PSF-2.0,
`vendored_stdlib/`); RustPython (MIT, fallback donor only); p2w and kohebi
specs (design reference only). Nuitka (AGPL) is a subprocess tool only —
never vendored or linked.

## Status (as of 2026-11-29, trunk `50aaf65b`)

The project is mid-build, executing a hierarchical plan tree
(`plans/antipythony/`). The top-level plan is functionally complete: Plans
00-04 and Plan 10 staged band S1 have landed, terminated by the T3
pydantic/pydantic_core import GREEN. Remaining work is depth (Plan 02.08
surface gaps, Plan 05 T4/T5 walls, Plan 10 S2 buffer protocol) and the
2026-11-27..29 hardening waves described below. Current state:

| Plan | Scope | Status |
| --- | --- | --- |
| 00 Foundation | workspace scaffold, license gates, compat contract, spec pack, conformance harness | COMPLETE |
| 01 Frontend/IR | parser (ruff wrapper), IR, lowering, verifier | COMPLETE |
| 02 Native backend | object model, executor, classes, GC, stdlib modules, threading, tier-1 JIT, no-GIL, AoT binary, scheduler | **COMPLETE through 02.09** — tier-1 JIT bench gate PASS (2.07x conservative geomean, floor 1.5x); AoT native binary verified (macOS aarch64); the GIL is deleted (no-GIL swap landed); 02.08 stdlib slice green; 02.10 scheduler stages 2b/2c landed. REMAINING (depth): 02.08-full per the coverage-audit gap list (iter(<genexpr>) wedge, OUT-face spec amendment, ~16 named surface gaps), T121 release re-verify in a quiet window |
| 03 WASM backend | ap-ir to WasmGC, wasmtime host | **COMPLETE** - 51/51 corpus cases byte-exact (stdout/stderr/rc) through the ap-host CLI in both build profiles; generators/comprehensions/match/try-raise-inside-generators all land via a br_table segment-machine emitter; resumable genexpr fibers; A-3/D6 byte-exactness tolerance WITHDRAWN for the wasm-lowered surface (docs/03-wasm-backend/03.07-report.md) |
| 04 Packaging | uv integration, CLI, release/install | **COMPLETE** - 04.01/02 (uv fetch + purity + cache), 04.03 (release CI matrix + checksums + install script + fresh-machine smoke), 04.04 (`build --wasm` + `host` verb + docs/run-wasm-anywhere.md), 04.05 (hybrid artifact: native binary with embedded wasm payload, `--emit-wasm` extraction, embedded-host execution) |
| 05 Ecosystem T2 | pytest gate, tier-2 fixtures | T1 (scrapy) GREEN, T2 (pytest) GREEN; **T3 (hermes-agent) REACH — pydantic + pydantic_core import GREEN**; T4 (fastapi) walls mapped; T5 (comfyui) blocked on full Plan 10 (priced) |
| 10 C extensions (stretch) | CPython C-API subset | **staged band S1 LANDED** (~250 container/object-protocol/error-tb/hard-member surfaces; pydantic-core probe GREEN, 110-symbol residual landed). REMAINING: S2 buffer-protocol tier (first structural wall), the 47 S2/S4 structural C-API delta for T5, 15 recorded CPython-arm differential divergences |

### Recent hardening (2026-11-27 .. 2026-11-29)

- **Unsafe-Rust soundness audit** (`.hermes/audits/unsafe-soundness/`):
  per-site review of all 796 unsafe sites. All 7 UNSOUND findings fixed
  (select negative-fd stack write, PyMutex_Lock self-deadlock, three
  exports.rs null/negative guards, capture-point unwind leak); 23 staged
  `unsafe impl Send/Sync` markers retired to compiler-proven auto traits
  (the 02.09b flip had already converted the interiors to Mutex/RwLock/
  atomics); the AoT manifest walk is now alignment-proof.
- **Bughunt fix waves** (`.hermes/audits/2026-11-29-bughunt-fixall.md`):
  every open finding from the 2026-11-26/27 bughunt dispositioned — A2/A11
  (rjust MemoryError, negative-step slice.indices), B2/F1 (lone-surrogate
  WTF-8 walkers — no more UB abort), C1 (weakref dead-flip on
  refcount-death), I5 (dotted native-module imports), G1/G3/G8/G10/G12
  (C-API correctness; G8 removed unsafe), and the wasm residuals (D9
  dynamic-float repr, D10/D2 bigint limb arithmetic + 3+-limb print, all
  byte-exact). These land on the integration branch
  `fixwave-unsafe-soundness`; see that branch's `NEXT-UNSAFE-FIXWAVE.md`.

### What works today

Parse to IR to verify to execution on FOUR backends: the tier-0 tree
walker, the tier-1 JIT (typed i64-smi regions, guards, cold twin, background
tier-up driver, boxed OSR), the AoT object-file pipeline
(`antipythony build app.py -o app` — a native Mach-O binary that needs no
interpreter at runtime), and the WasmGC compiler (`antipythony build
--wasm app.py` — a portable sandboxed module runnable via the shipped
ap-host runner, the `antipythony host` verb, system wasmtime, or a
browser; `build --hybrid` embeds the wasm payload inside the native
binary with --emit-wasm extraction). No GIL: threads are real OS
threads with per-object locking. Generators and genexprs (PEP-342 lazy,
resumable fiber frames, concurrency-safe), closures, exceptions with
CPython-format per-instrument tracebacks, classes with MRO and
metaclasses, match statements, comprehensions, f-strings, dict/list/str
method surfaces, weakrefs, a tracing collector with safepoint semantics,
and the full 53-module spec-05 stdlib surface (31 native + 22 vendored,
stdlib conformance slice 48/48) run differentially against CPython 3.14.
Unboxed integer lists halve per-element memory (16B -> 8B).

### Measured benefits vs CPython 3.14

Full synthesis with sources and measurement conditions:
`docs/benefits-vs-cpython.md`. Headlines (all byte-exact-gated):

#### Primitive builtin throughput (post-merge re-run: bytecode mode, 2026-12-01)

Native builtin speed vs CPython 3.14.7, same machine (Mac M2 Ultra), release
binary freshly built from the reconciled branch `main-lineage-reconcile`
@ `417c247a` (SHA-256 `d8f3a71a…e822`, mtime 2026-12-01 11:34 MST), best-of-5
min, 48 KiB + 1 MiB workloads, GB/s throughput. The stored JSON was
regenerated in **candidate bytecode mode** (`APX_TIER=bytecode`) — 64 rows,
**22 PASS / 42 FAIL / 0 ERROR**. Source of truth:
`tests/bench/primitive/bench_report.json`; the stale tree-walker-era narrative
is in `docs/primitive-perf-report.md`. Charts:
`docs/primitive-perf-chart.svg` and
`docs/fast-path-speedup-vs-cpython.svg` (both regenerated from the JSON by
the committed generators). Full method, gate status and honest gaps:
`docs/fast-path-report.md`. Every surface is gated byte-exact vs CPython
(stdout AND exception text) in both tree0 and bytecode modes.

**Fast-path exit gate: PARITY NOT MET (reported, not papered over).** The
simple mean ratio vs CPython is **2.528x** (>= 1.5x floor PASS; geomean
0.855x), but **0 of 18** walk-bound rows reach 1.0x: dict.getitem
0.259-0.349x, dict.build 0.164-0.165x, `list.sort` 0.717-0.841x,
`sorted()` 0.782-0.906x, `str.join` 0.444-0.577x, `str.split` 0.076-0.077x,
`json.loads` 0.343-0.444x. The default tier flip stays a USER GATE.
`str.upper`/`str.replace`/`str.find` regressed to 0.016-0.22x versus the
pre-merge (fp-lineage) numbers because reconciled main carries the
surrogate-exact string path (`fdf6b75f`), which allocates per code point;
measured tier-independent and documented in `docs/fast-path-report.md`.

**Antipythony faster than CPython:**

| primitive | antipythony vs CPython |
|---|---|
| base64.b64decode | **6.3-23.4x faster** |
| binascii.a2b_base64 | **5.3-18.6x faster** |
| base64.b64encode | **4.1-16.6x faster** |
| binascii.b2a_base64 | **4.1-11.8x faster** |
| zlib.compress | **2.4-7.1x faster** |
| binascii.unhexlify | **3.5-5.2x faster** |
| int(str), decimal strings | **2.6-4.5x faster** |
| int.to_bytes | **2.8-3.8x faster** |
| binascii.hexlify | **1.2-2.7x faster** |
| int.from_bytes | **1.6-2.2x faster** |
| hex(big_int) | **1.9-2.1x faster** (was 0.78x — merged #68) |
| zlib.decompress | **1.09-1.43x faster** |
| json.dumps | **1.17-1.23x faster** |

Structural wins from the same campaign: building a 100k-element int
list dropped from 17.6s to 8.2ms (2100x — an O(n²) iterator pull and a
GC-registry bug); dict build/lookup on 32k int keys dropped from
~2000-3100x slower to 11-74x slower.

**Still slower than CPython (honest, with filed levers):**

| primitive | vs CPython (bytecode re-run) | known lever |
|---|---|---|
| dict.get (bound method) | 0.23-0.28x (was 0.07x in the 11-28 JSON) | #83 pre-hashed probe landed; BoundMethod mint ~1.5µs + walk floor remain |
| dict.build / getitem / iter (int keys) | 0.16-0.35x (was 0.05-0.13x) | tier-0 walk floor + registry insert; batching/nursery filed |
| list.sort | 0.72-0.84x | homogeneous int-compare fast-path arm (filed) |
| sorted(list[int]) | 0.78-0.91x | closest row to parity; still under 1.0x |
| str.join | 0.44-0.58x | homogeneous list-of-str bulk join (filed) |
| json.loads | 0.34-0.44x | registry insert ~985ns/container — batching/nursery filed |
| str.find | 0.22x | surrogate-exact path (`fdf6b75f`) |
| str.split | 0.076-0.077x | per-piece Value/Gc allocation |
| str.replace | 0.033-0.035x | surrogate-exact path (`fdf6b75f`) |
| str.upper | 0.016-0.017x | surrogate-exact path allocates a Vec per code point (`methods.rs:1840`) — ASCII-scan fast path unfiled |
| hashlib.sha256 | 0.53-0.71x | OpenSSL crypto-extension backend class |
| hashlib.md5 | 0.77-0.86x | no aarch64 hw path exists in any Rust crate |

(int.to_bytes PASSES at 2.77-3.79x, int(str) at 2.62-4.47x and hex(big_int)
at 1.89-2.10x in the post-merge re-run; hex(big_int) was FAIL in every
earlier table — the merged #68 one-pass hex kernel is the win.)

(b64 encode/decode FAIL rows in the JSON are vs the upstream NEON PR
#162443 line of 24/14 GB/s — measured on M5 Max hardware; on this M2
Ultra antipythony is 4.1-23.4x faster than CPython-as-shipped, and those
four rows FAIL the target gate, not the CPython comparison.)


- Tier-1 JIT: 2.07x conservative geomean over tier-0 (floor 1.5x);
  int-sum loop 3.20x, int-mul 2.65x (release builds, best-of methodology).
- No-GIL threading: profile-pinned re-baseline (2026-11-20): release
  1.05x on a sized 1.4s serial leg, at parity with the 02.09 gate band;
  the original 3.31x was a debug-profile measurement (debug still shows
  3.05x); measured 75% bookkeeping overhead means lock-free per-frame
  line tracking yields ~3.9x release (filed, T121-REBASELINE.md).
- Unboxed int lists: ~32-36% less memory on 2M-element lists.
- AoT binary: starts in 0.69x the time of the JIT run path; 17.7 MB,
  links only libSystem. Hybrid artifact: the same native binary with the
  wasm module embedded (33 MB release); extraction byte-identical to a
  fresh build --wasm.
- WasmGC: 51/51 corpus cases byte-exact (stdout/stderr/rc) vs CPython
  3.14 pins through the ap-host CLI in both build profiles; startup
  (time to first output byte) ~39 ms median release; browser smoke
  verified in Chrome 157 headless (native WasmGC + exception handling).
- Ecosystem: scrapy 2.19.0 crawls byte-identical to CPython (T1 GREEN);
  pytest 9.1.1 runs suites verdict-identical (T2 GREEN); 24 CJK codecs at
  1056/1056 differential parity.

Conformance corpus: pass-rate source of truth is `plans/**/PROGRESS.md`.
Pre-Wasm pass bar (Amendment A-3): semantics must be exact; byte-exactness
divergences are tracked as GitHub issues, not blocking.

Real-software targets, current state:

- T1 scrapy 2.19.0: GREEN (2026-10-25). Harness spider + full
  CrawlerProcess crawl both byte-identical to CPython; native multibyte
  CJK codecs landed (24 codecs, 1056/1056) unblocking response.text
  (docs/t1-gate.md).
- T2 pytest 9.1.1: GREEN (2026-10-28). pytest.main runs suites
  verdict-identical with CPython under default config; tier-2 fixtures
  (tmp_path, monkeypatch, generator fixtures, parametrize) pass.
- T3 hermes-agent / T4 fastapi: blocked on pydantic-core (Rust extension)
  — Plan 10.01 survey in flight (wheel symbol scans measured; pydantic-core
  ships a single .so with zero undefined Py symbols — a pyo3 abi3-style
  build; report pending).
- T5 comfyui: blocked on full Plan 10 (torch and friends).

The end goal is measured against real software, in tiers: run scrapy
(T1), pytest (T2), hermes-agent (T3), fastapi (T4), comfyui (T5).
These targets are internal test data only, never published. See
`docs/path-to-targets.md`.

## Architecture

Rust workspace, one crate per layer. The dependency rule: backends depend
on `ap-ir`; nothing depends sideways, and the object-model ABI in `ap-obj`
is the only seam the two backends may implement.

```
crates/
  ap-parse/          ruff parser wrapper -> typed AST (owns the Python version pin)
  ap-ir/             compiler IR: types, ops, module/function bodies (no backends)
  ap-obj/            Python object model: values, types, dispatch, exceptions
  ap-gc/             GC: heap trait, collector, safepoints (MMTk swap design in docs/)
  ap-run/            tier-0 executor over ap-ir using ap-obj (the correctness baseline)
  ap-codegen-native/ ap-ir -> Cranelift CLIF -> tier-1 JIT / AoT object files (LANDED)
  ap-codegen-wasm/   ap-ir -> WasmGC module emitter (COMPLETE: segment-machine generator lowering, 51/51 byte-exact)
  ap-host/           wasmtime host runner + `ap-host run` CLI + WASI imports + versioned aprt ABI (COMPLETE)
  ap-cli/            the `antipythony` binary: run/build/new/add/cache verbs
  ap-pack/           uv pure-wheel fetch + content-addressed site-packages (Plan 04.01/04.02 landed)
  ap-conform/        differential conformance runner (spawns CPython, diffs bytes; --impl-binary for AoT)
  xtask/             build tasks: notices generation + drift check
```

Pipeline: `Python source -> ap-parse (AST) -> ap-ir (IR) -> verify ->
ap-run (tier-0) or ap-codegen-native (tier-1 JIT / AoT) or
ap-codegen-wasm (WasmGC, executed by ap-host or any WasmGC engine)`. Tier-1 must be invisible: any observable difference
between tier-0 and tier-1 output is a bug.

Key documents:

- `plans/antipythony/master.md` - the contract. Locked decisions, crate
  layout, license table, ecosystem tiers.
- `docs/compat-contract.md` - the CPython 3.14.0 compatibility contract:
  supported v1 subset, documented divergences, fail-loud rules.
- `docs/spec/` - the spec pack (S-NN-NN clause ids). The single source of
  truth for semantics. Test suites are written from it, never from
  implementation code.
- `docs/benefits-vs-cpython.md` - measured benefits over CPython 3.14,
  with sources and measurement conditions.
- `docs/tier1-bench.md` - the tier-1 bench gate (2.07x geomean, methodology).
- `docs/aot-binary-gate.md` - the AoT binary gate (sizes, startup, targets).
- `tests/README.md` - corpus layout and the rules that keep goldens honest.
- `AGENTS.md` - operational state and durable conventions for
  agent-driven development on this repo.

## Development quick start

Requirements:

- Rust 1.94.0 (Homebrew toolchain; `rust-toolchain.toml` pins it for rustup
  environments).
- A real CPython 3.14 on PATH as `python3.14` (the reference interpreter
  for all differential tests; suites use `/opt/homebrew/bin/python3.14` on
  macOS).
- pytest (`pip install pytest`) for the conformance suite.

Build and test:

```
cargo build --workspace
cargo test --workspace          # Rust unit + differential integration tests
pytest tests/                   # full conformance suite (slow; per-suite is fine)
cargo run -p xtask -- notices --check   # THIRD_PARTY_NOTICES drift gate
cargo fmt --check
```

Run Python on the tier-0 executor:

```
cargo run -p ap-cli --bin ap-run-eval -- path/to/script.py
```

Run through the tier-1 JIT (adaptive; falls back to tier-0 per function):

```
cargo run -p ap-cli --bin ap-run-eval -- --tier adaptive path/to/script.py
```

Build a standalone native binary:

```
cargo build --release -p ap-cli -p ap-aot-crt
cargo run -p ap-cli --bin antipythony -- build app.py -o app
./app
```

Testability CLIs (each suite drives one; see `tests/README.md`):

| Binary | Purpose |
| --- | --- |
| `ap-parse-check` | parse diagnostics (`crates/ap-parse/src/bin/ap_parse_check.rs`) |
| `ap-ir-dump` | parse + lower + print IR (`--verify` mode too) |
| `ap-verify-dump` | print one verifier diagnostic per line |
| `ap-run-eval` | execute a file at tier-0 or adaptive (`--tier 0|adaptive`) |
| `ap-obj-eval` | object-model expression evaluation |
| `ap-conform` | differential runner: `ap-conform run --corpus <cases> --impl <cmd>`; `--impl-binary` for AoT artifacts |
| `antipythony` | the user CLI: `run` / `build` / `new` / `add` / `cache gc` |

## How correctness is enforced

1. The spec pack (`docs/spec/`) defines semantics with clause ids.
2. Every corpus case in `tests/corpus/<family>/` starts with
   `# Cites: <clause ids>`; `tests/corpus_traceability/` fails if any
   citation does not resolve.
3. Expected outputs are pinned bytes generated from live CPython
   (`expected/*.out|.err|.rc`). A corpus case is never weakened to pass a
   gate; environment-dependent goldens get regenerated with a documented
   correction note.
4. Implementation leaves and test leaves are written by different agents
   from the spec, never from implementation code.
5. Exit gates are per-leaf and listed in each plan's `orchestrator.md`.

## Repository layout

```
AGENTS.md                operational state + agent conventions (cross-session memory)
plans/antipythony/       the plan tree: master.md, per-plan orchestrators + PROGRESS.md
crates/                  the Rust workspace (13 crates, above)
docs/                    compat contract, spec pack, design notes, benefits summary, path-to-targets
tests/                   pytest suites (t01..t16) + differential corpus + lints
vendored_stdlib/         pure-Python stdlib files from CPython (PSF-2.0; NOTICE.md)
LICENSES/                license texts incl. vendored-stdlib notes
THIRD_PARTY_NOTICES      generated by `cargo run -p xtask -- notices`
deny.toml                cargo-deny allow-list config
.github/workflows/       CI gates (see docs/development.md)
```

## Further documentation

- `docs/development.md` - dev workflow, CI, testing the tests.
- `docs/architecture.md` - crate-by-crate detail and data flow.
- `docs/conformance.md` - the differential conformance methodology.
- `docs/compat-contract.md` - what is compatible, what diverges, and why.
- `docs/path-to-targets.md` - the T1-T5 ecosystem target dependency analysis.
- `docs/benefits-vs-cpython.md` - measured benefits over CPython 3.14.
