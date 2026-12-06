# NEXT-NEON-MD5 — NEON MD5 kernel for hashlib.md5: HONEST NO-WIN (kernel built, measured, loses to CC_MD5)

Session: 2026-12-05, worktree `/Users/caimlas/git/.wt/perf-neonmd5`
(branch `perf-neonmd5` @ base `2db2fd4e`). Leaf spec:
`plans/primitive-perf/leaves/NEON-MD5-KERNEL.md` (NO-WIN is a valid landing).

## 1. What was built (the kernel IS implemented and byte-exact)

Standalone microbench (scratch, `/tmp/neonmd5-bench`, not vendored — see §5)
with three single-message MD5s + the multi-buffer ceiling probe, all
cross-checked against each other and CC_MD5:

1. **scalar** — reference Rust scalar (matches CC_MD5 on 0..1MiB sweep).
2. **NEON packed** (the leaf spec's shape): a,b,c,d replicated in all 4
   lanes of u32x4; F/G/H/I via `vbslq_u32` selects; rotate via
   shift-pair + `vorrq_u32`; K constants and message words broadcast.
   Debugged to byte-exact vs CC_MD5 (per-round trace; one real bug found:
   the IV must not be re-added at block end — the scalar add-back IS the
   accumulator add).
3. **NEON 4-way multi-buffer** (4 INDEPENDENT messages, one per lane) —
   the honest ceiling of the technique; byte-exact on all 4 lanes.

## 2. Measured results (Apple M2 Ultra, release, lto, best-of-5 per run)

48KiB row (2000 iters/run; 3 runs, load 1.4-10.2):

| kernel                  | GB/s per run            | median |
|-------------------------|-------------------------|--------|
| CC_MD5 (current binding)| 0.670 / 0.655 / 0.588   | 0.655  |
| md5_scalar              | 0.204-0.286             | ~0.24  |
| NEON packed             | 0.209 / 0.211 / 0.192   | 0.209  |
| NEON 4-way (4 msgs)     | 0.411-0.815 aggregate   | ~0.73  |

1MiB row (300 iters/run; 3 runs):

| kernel                  | GB/s per run            | median |
|-------------------------|-------------------------|--------|
| CC_MD5                  | 0.386 / 0.667 / 0.657   | 0.657  |
| md5_scalar              | 0.154-0.283             | ~0.25  |
| NEON packed             | 0.228 / 0.232 / 0.233   | 0.232  |
| NEON 4-way (aggregate)  | 0.760-0.813             | ~0.80  |

## 3. Why the NEON packed kernel cannot win (the math)

- MD5's round chain is FULLY serially dependent: each round's `b_next`
  feeds the next round's `a` input through 3 adds + 1 rotate. At ~6
  cycles/round latency floor x 64 rounds x 1 block/64B, the silicon
  ceiling for ANY single-message implementation is ~0.65-0.7 GB/s on
  this core — CC_MD5 (hand-tuned asm) already SITS AT the floor.
- The packed NEON form computes 4 IDENTICAL lanes (wasted ALU); the
  dependency chain is not shortened by one cycle. Measured: 2.8-3.1x
  SLOWER than CC_MD5 (0.21-0.23 vs 0.59-0.67 GB/s).
- The 4-way multi-buffer kernel genuinely utilizes the lanes: ~0.80
  GB/s aggregate = **~0.20 GB/s per message** — 3.3x slower per message
  than CC_MD5. It only wins when you have 4+ independent messages, and
  `hashlib.md5(data)` is ONE message; MD5's Merkle-Damgård chaining
  makes splitting one message impossible. The technique is structurally
  inapplicable to this surface (this is why intel's multi-buffer lib
  applies it to SHA-256 over many TLS sessions, not to one buffer).

## 4. Gates run on the branch (clean tree, base 2db2fd4e, crypto-ffi release build, fresh CARGO_TARGET_DIR=target-cryptoffi)

- crypto_backend lib tests (RFC 1321 + length sweep 0..=192 + 48KiB +
  1MiB + hex_fixed): **3 passed / 0 failed**.
- fused_hashlib_differential: **17 passed / 0 failed**.
- fix_sha_zlib driver: CPython-leg 818 lines vs
  antipythony-leg 818 lines; **20 diffs, all the documented pre-existing
  zlib-rs CORRUPT-row message-text class**; **0 hashlib divergences**
  (all 68 md5 lines byte-exact).
- 3-run P05 harness medians (frozen run_bench.py, fresh binary):
  md5 48KiB = 0.624 vs 0.734 GB/s CPython = **0.851x**;
  md5 1MiB = 0.679 vs 0.759 = **0.894x** — baseline band (0.87-0.95x),
  unchanged; no code change landed, as expected.

## 5. Verdict

**NO-WIN.** The NEON packed kernel loses to CC_MD5 by ~3x; the
dependency chain makes >1.0x unreachable for a single-message MD5 on
this surface, and the multi-buffer technique needs 4+ independent
messages that hashlib.md5 never supplies. Per the leaf: **keep the
CC_MD5 binding**. No production source was modified; tree is clean at
base `2db2fd4e` (nothing to commit; the honest no-win record is this
file). The microbench source is parked at `/tmp/neonmd5-bench/src/main.rs`
if a future leaf ever wants the 4-way kernel (e.g. an asyncio/hashlib
threadpool row with many independent messages).

## 6. Handoff

- The md5 rows' honest ceiling on macOS/aarch64 is CC_MD5 itself; the
  0.85-0.95x gap vs CPython is wrapper/clone tax + silicon variance, not
  compute (confirmed independently by 8d337e99's ctypes dissection).
- sha256's >1.0x path is unaffected (SHA256H hardware instructions —
  SHA256H-KERNEL.md leaf).
- If the owner ruling ever allows batching independent md5 calls at the
  Python API level (e.g. a `hashlib.md5_batch([...])` extension), the
  4-way kernel from this session is the right shape: ~0.80 GB/s
  aggregate in ONE thread vs ~0.25 GB/s for 4 sequential scalar hashes
  in the same thread (~3.2x), though still 3.3x slower per-message than
  CC_MD5 (0.20 vs 0.65 GB/s) — worth it only for many-small-messages
  shapes.
