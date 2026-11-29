# D10/D2 verification on current main + wasm fixes (2026-11-29)

Leaf: plans/bughunt-opens-20261128/04-wasm/03-wasm-bigint-coordination.md
Verifier: orchestrator, first-hand (no subagent).
Binary: /Users/caimlas/git/.bhtargets/wasm/debug/antipythony, built from
branch plan/bh-wasm (main cc2976d + commit 71bd376, D9/D11).
Method: `antipythony build --wasm big.py` then `antipythony host big.wasm`,
stdout compared against /opt/homebrew/bin/python3.14 (3.14.7).

## Results

| probe | CPython 3.14.7 | ours (wasm) | verdict |
|---|---|---|---|
| `print(9007199254740993 == 9007199254740992)` | `False` | `True` | D10 STILL OPEN |
| `print(3037000500 * 3037000500)` | `9223372037000250000` | `9223372037000250000` | D2 mul FIXED |
| `print(2**64)` | `18446744073709551616` | `0` | OPEN (documented 3-limb print gap) |
| `print(2**64 + 1)` | `18446744073709551617` | `1` | OPEN (same gap) |
| `print(-(2**63) - 1)` | `-9223372036854775809` | `-9223372036854775809` | matches by i64 wrap |

Overall output differs from CPython, rc 0 on both sides.

## Disposition

D10/D2 is NOT closable by verification.

- D2 (i64 multiplication overflow) is fixed for the tested shape.
- D10 (integer comparison at and above 2^53) is still open: the compare path
  promotes to f64, so 9007199254740993 and 9007199254740992 compare equal.
- Integer literals and `**` results above i64 wrap instead of widening; the
  owning branch already documents this as the "3-limb print gap" in
  plans/antipythony/03-wasm-backend/NEXT-WASM-BIGINT.md:245-249.

Owning work stays with branch fix-wasm-bigint (and leaf-wasm-bigint2). Per the
coordination leaf's contract, no prelude compare/binop arm was edited here.
