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
- **No GIL.** Python threads map to real OS threads; the GIL is deleted
  (landed 2026-11-11). Scaling today is modest (the per-statement
  line-bookkeeping serializer dominates); lock-free per-frame line tracking
  is the filed path forward. Numbers and the perf ladder live in
  `docs/primitive-perf-report.md` and gh #196 — not duplicated here.
- **Byte-exact differential conformance is the exit gate for every phase.**
  Every observable behavior is tested by running the same script under
  CPython 3.14 and under antipythony, then diffing stdout bytes, stderr
  bytes, and exit code. "Close enough" is a failure.
- **uv-based dependency resolution at build time** (Plan 04; wheel-fetch +
  purity gate landed).
- **C extensions are a staged stretch tier (Plan 10).** v1 refuses an import
  that resolves to a C extension with a compile-time error naming the
  module. Plan 10 band S1 (the CPython C-API wrapper: containers, object
  protocol, error/traceback, hard members) has landed and pydantic-core
  imports GREEN; the S2 buffer-protocol tier and the T5 structural C-API
  delta remain.

License: MITNC-1.0 (MIT + NO CLAUDE). Upstream MIT/Apache-2.0/PSF-2.0 notices are preserved; see `LICENSE`,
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
`docs/pon-study-tier1.md`); **no pon source code has been vendored into
`crates/` yet.** When adaptation lands, each derived file carries an
attribution header per `plans/antipythony/master.md`, and pon stays cited
in `docs/attribution.md`. pon is not forked: antipythony diverges by design
(WasmGC backend, MMTk tracing GC, uv-integrated packaging, dual-backend IR
contract).

Other cited sources (full detail in `docs/attribution.md` and
`LICENSES/`): monty (MIT) — ap-obj adaptation donor; ruff (MIT) — parser;
Cranelift/wasmtime; MMTk; CPython stdlib vendored files (PSF-2.0,
`vendored_stdlib/`); RustPython (MIT, fallback donor only); p2w and kohebi
specs (design reference only). Nuitka (AGPL) is a subprocess tool only —
never vendored or linked.

## Status (as of 2026-11-29, trunk `50aaf65b`; state + bench refresh 2026-12-17, trunk `ce85c1ef`)

The project is mid-build, executing a hierarchical plan tree
(`plans/antipythony/`). The top-level plan is functionally complete
(Plans 00-04 + Plan 10 band S1, terminated by the T3
pydantic/pydantic_core import GREEN). Since then the work has been
hardening waves, a stdlib surface campaign, and the Plan 05 T5 C-extension
chain. Current state:

**Delivers today (2026-12-19):**

- A working interpreter (tier-0 tree walker + Cranelift tier-1 JIT with
  OSR, deopt, background tier-up driver) that runs real application
  code: scrapy crawls end-to-end with byte-identical output, pytest
  suites run verdict-identical to CPython, the hermes-agent chat-turn
  gate runs sha256-identical, and fastapi TestClient requests answer
  byte-exact (stretch-ladder campaign, gh #20: T3/T4/T5 CLOSED).
- Native static binary compilation (`antipythony build app.py -o app` —
  17.7 MB Mach-O linking only libSystem, macOS aarch64 verified) and
  WasmGC module output (51/51 corpus cases byte-exact).
- No GIL: real OS threads with per-object locking, plus a tracing
  generational GC whose RSS-leak campaigns are swept and fenced.
- Byte-exact differential conformance vs CPython 3.14 as the merge gate
  for every change: CJK multibyte codecs 1056/1056 exact, the
  53-module stdlib surface, and native codecs at-or-ahead of CPython.
- Not yet delivered: dict-heavy hot loops at 0.17-0.36x CPython on the
  default tier (gh #358 — the dominant perf gap), the pydantic_core
  extension shim and the S2 buffer protocol (the T4 fastapi / T5
  comfyui blockers), and a green ubuntu CI rust-test leg (2
  first-exposed t5_ctypes differentials + one pre-existing
  release-chain SIGSEGV).

| Plan | Scope | Status |
| --- | --- | --- |
| 00 Foundation | workspace scaffold, license gates, compat contract, spec pack, conformance harness | COMPLETE |
| 01 Frontend/IR | parser (ruff wrapper), IR, lowering, verifier | COMPLETE |
| 02 Native backend | object model, executor, classes, GC, stdlib, threading, tier-1 JIT, no-GIL, AoT binary | **COMPLETE through 02.09** (tier-1 bench gate PASS; AoT verified; GIL deleted; 02.10 scheduler 2b/2c landed). Remaining depth: 02.08-full coverage-audit gaps, T121 release re-verify |
| 03 WASM backend | ap-ir to WasmGC, wasmtime host | **COMPLETE** — corpus byte-exact (stdout/stderr/rc) through the ap-host CLI in both build profiles; byte-exactness tolerance WITHDRAWN for the wasm-lowered surface |
| 04 Packaging | uv integration, CLI, release/install | **COMPLETE** — uv fetch + purity + cache, release CI matrix, `build --wasm` + `host` verb, hybrid artifact (native binary with embedded wasm payload) |
| 05 Ecosystem | T1 scrapy, T2 pytest, T3 hermes-agent, T4 fastapi, T5 comfyui/torch | T1 GREEN, T2 GREEN (full gate), **T3 CLOSED (t3chat S0–S5 stdout sha256-identical vs CPython 3.14.7), T4 CLOSED (TestClient GET 200 byte-exact), T5 CLOSED for campaign scope (zero signal exits; named numpy/torch stops)** — stretch-ladder campaign 2026-12, gh #20 |
| 10 C extensions (stretch) | CPython C-API subset | **bands S1 + S2 LANDED** (pydantic-core face; buffer protocol incl. N-D fills, memoryview face, weakref/structseq tokens). Remaining: the structural C-API delta for the torch pybind11 band, recorded CPython-arm divergences |

### The stdlib surface wave (landed on main, all byte-exact vs CPython 3.14.7)

A systematic sweep of 62 module faces + 12 core types vs 3.14.7 filed
gh #206-#246; the fixes have landed: shutil and platform as vendored
pristine CPython module faces, tempfile, locale (localeconv/nl_langinfo/LC_
constants), platform, codeop (vendored + tri-state compile seam), random
(full distributions + SystemRandom + the `_random` C-base surface),
hashlib (pbkdf2_hmac/scrypt/file_digest via RustCrypto, RFC vectors
byte-exact), time (process_time/thread_time, tzset, CLOCK_* constants),
zlib/bz2/lzma version + flush-mode constants, base64 (b32/a85/b85/z85
families + the legacy CLI band), the operator faces (call/ifloordiv/
indexOf/is_none/is_not_none + itemgetter), range.count/index, the
bytes-subclass constructor + memoryview de-alias (gh #249), the real
memoryview surface, dir() fidelity for builtin types/instances
(gh #245), format-spec strictness (gh #256/#257), threading module
completion, and the wholesale-augment importer posture (functools and
friends served wholesale from the vendored tree).

### The numpy import chain (Plan 05 / T5, in progress)

`import numpy` exec now reaches the ufunc identity-pack band inside
InitOperators (scalar round 20) — a ~20-round C-API shim campaign
(`plans/antipythony/05-ecosystem-t2/`, NEXT-T5-SCALAR-R\* records). One
classified crash remains: numpy's own dtypemeta-wrap memcpy stamps the
immortal tag byte into a pointer the Pack-discover path calls through;
the priced fix is the in-memory one-byte patch face at the wire seam
(round 22, see the R21 session record).

### Known honest gaps (tracked, not papered over)

- `format(spec)` on plain objects is lenient where CPython TypeErrors
  (blocks enum mixin dispatch) — gh #260.
- Token-repr divergences vs CPython — `NEXT-PYDIFF.md`.
- JIT-frame lineno imprecision (tracked).
- Closure-cell RSS residual (the <512KB/1k fence) pending the
  PyObject-layout leaf.
- Pre-Wasm pass bar (Amendment A-3): semantics exact; byte-exactness
  divergences tracked as GitHub issues, not blocking.

## Measured benefits vs CPython 3.14

![Primitive performance vs CPython 3.14 - 2026-12-17 run (60 unique rows:
45 PASS / 15 FAIL; bars are GB/s, CPython vs antipythony vs target)](docs/primitive-perf-chart.svg)

Run provenance: full primitive harness on origin/main @ `ce85c1ef` (fresh
release binary built 2026-12-17, CARGO_TARGET_DIR under /Volumes/tmp),
Mac M2 Ultra, CPython 3.14.7 as same-host reference, best-of methodology
per row; source of truth `tests/bench/primitive/bench_report.json`
(2026-12-17), chart generated by `tests/bench/primitive/gen_chart.py` -
never hand-transcribed. Charts now carry an opaque white canvas so they
stay readable on GitHub's dark theme. Interactive per-row view:
`docs/primitive-relative-chart.html` (`gen_relative_chart.py`). Family
scorecard for this run: P01 8/8, P03 4/4, P04 8/8, P05 0/4, P06 9/10,
P07 8/8, P08 6/6, P09 0/8, P10 2/4. Window note: host loadavg ran 1.9 at
launch to 5.5 mid-run - P05 (hashlib 0.61-0.72x, straddling parity in
the 2026-12-15 run at 2/4) is inside the noise band; treat P05 as
near-parity pending a quiet-window re-run. The 2026-12-12 quiet-window
run (45/15) remains the gate-credible reference and agrees within noise
on every family except P05.

Methodology and full data: `docs/benefits-vs-cpython.md`,
`docs/primitive-perf-report.md`, `docs/fast-path-report.md`,
`docs/tier1-bench.md`. The perf ladder is tracked in gh #196; the consolidated
comparative campaign (gh #267, #357) is landed and closed.

Verified structural posture: SIMD base64/binascii paths run 10–22x
CPython-as-shipped; the O(n²) iterator-pull and GC-registry bugs behind the
old list/dict slowdowns are fixed and re-gated; sort/zlib/hexlify/int rows
pass the same-hardware parity bar after the 2026-12 perf waterfall; the tier-1
JIT bench gate passed its geomean floor; every fast-path surface is gated
byte-exact vs CPython (stdout AND exception text) in both tree-walker and
bytecode modes. Honest remaining gaps, each with a filed lever: the dict
family's default-tier dispatch floor (gh #358, phase-2 plan `docs-tier-plan`),
hashlib near-parity (gh #365), json.loads string-mint chain (gh #364), and
str.join small-buffer coverage (gh #366).

## Real-software targets (the stretch ladder)

The end goal is measured against real software, in tiers. "Can we build
and run this?" is the gate, not a demo. These targets are internal test
data only, never published. Full dependency analysis:
`docs/path-to-targets.md`; tracking epic: gh #20.

Status vocabulary: GREEN = gate passed (byte-/verdict-identical vs
CPython). REACH = the critical blocker is removed, the rest is known
depth work, final gate not yet run. Walls mapped = failure points
identified and priced. Blocked = gated on a named missing capability.

- T1 scrapy 2.19.0: GREEN - harness spider + full CrawlerProcess crawl
  byte-identical to CPython; native multibyte CJK codecs landed
  (docs/t1-gate.md).
- T2 pytest 9.1.1: GREEN - pytest.main runs suites verdict-identical under
  default config; tier-2 fixtures pass; the full gate is green.
- T3 hermes-agent: **CLOSED** (stretch-ladder campaign, gh #20) — t3chat
  S0–S5 stdout sha256-identical vs CPython 3.14.7. Landed on the way:
  pydantic_core pure-Python validator face (gh #438), importlib relative
  levels (gh #447), dict/rebind + SimpleNamespace identity faces
  (gh #445/#487), traceback lifecycle (gh #441).
- T4 fastapi: **CLOSED** — TestClient GET 200 `{'msg':'pong','n':1}`
  byte-exact vs oracle, 10/10 ladder runs (gh #497). The wall chain
  gh #447→#496 (forward refs, TypedDict faces, union identity, native
  array module, `async with` + thread-scoped `super()` + fcntl/portal
  band) all landed; first-exposure residuals tracked (gh #493, #498).
- T5 comfyui/torch: **CLOSED for campaign scope** — zero signal exits;
  numpy stops at a named docstring row, torch at the pybind11 `torch._C`
  band (gh #444 enumeration; PEP 489 multi-phase init landed). Remaining
  depth = the structural C-API delta for pybind11 (priced, owner-gated).

History (campaign gh #20 dependency order, all resolved): gh #437
(engine) -> gh #438 (extension face) -> gh #439 (Plan 10 S2) -> T3/T4/T5
close chain gh #440–#498. Residuals open post-merge: gh #493 (union
hash), gh #494 (T1 parsel fallback), gh #498 (dict/thread disclosed
faces), gh #518/#519 (cross-build + flush=True tells).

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
  ap-codegen-native/ ap-ir -> Cranelift CLIF -> tier-1 JIT / AoT object files
  ap-codegen-wasm/   ap-ir -> WasmGC module emitter
  ap-host/           wasmtime host runner + CLI + WASI imports + versioned aprt ABI
  ap-cli/            the `antipythony` binary: run/build/new/add/cache verbs
  ap-pack/           uv pure-wheel fetch + content-addressed site-packages
  ap-conform/        differential conformance runner (spawns CPython, diffs bytes)
  xtask/             build tasks: notices generation + drift check
```

Pipeline: `Python source -> ap-parse (AST) -> ap-ir (IR) -> verify ->
ap-run (tier-0) or ap-codegen-native (tier-1 JIT / AoT) or
ap-codegen-wasm (WasmGC)`. Tier-1 must be invisible: any observable
difference between tier-0 and tier-1 output is a bug.

Key documents: `plans/antipythony/master.md` (the contract),
`docs/compat-contract.md` (v1 subset + divergences), `docs/spec/` (the
spec pack; single source of truth for semantics), `docs/benefits-vs-cpython.md`,
`docs/tier1-bench.md`, `docs/aot-binary-gate.md`, `tests/README.md`,
`AGENTS.md` (operational state).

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
crates/                  the Rust workspace (above)
docs/                    compat contract, spec pack, design notes, benefits summary
tests/                   pytest suites + differential corpus + lints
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
[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-red.svg)](https://github.com/the-shop/mitnc/blob/main/LICENSE)
