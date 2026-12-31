# T5 R136 report — work log (fix/t5-r136)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r136 from origin/main @ f6ebd67aa (R135 tip, fetched first). Branch fix/t5-r136.
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r136 (fresh). /Volumes/tmp 43G free at start.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7).
- STATUS: IN PROGRESS.

## MISSION
1. Census the stock-default tiny-decode residual (~12% non-stationary — the flip blocker): which face answers the garbage at stock default; name the root with bytes.
2. Fix behind A/B proof: target 100/100 all-exact on the extended set (SUM/MIN/MAX/MEAN/DOT/KEEPDIMS/PRODINIT1/SUMINIT2) at stock default.
3. If 100/100: >=10 consecutive clean fenced stock-env streak (zero garbage in ANY op) -> flip the extended compute set default-ON + verification table. Else: named wall with exact bytes; iterate.

## NON-NEGOTIABLES
- probe-before-deref AND probe-before-STORE; NO synthesis (DNR-21); R49 real-registered-names.
- Do-not-reland ledger: d5f3c0e96 (10-gate default-ON conversion) preserved for owner posture decision — do NOT re-land on main; main stays default-OFF. R136 flip work (if any) happens on fix/t5-r136 only.
- Gates: 10 T5 suites SERIALIZED, dtypes band 17==17, zero signal exits stock posture, numpy .so stock 700142ac re-verified.


## SECTION 1 — THE STOCK-BAND CENSUS (root named with bytes)
The R135 "stock-default tiny-decode residual" reproduced on the flipped
branch binary (cbe901515 = d5f3c0e96 cherry-pick; stock = zero APX_CE_*,
ANTIPTYHONY_PATH the only env): ~12% of probe runs answered ONE op with
band garbage (fresh 80-run sample: 7 fails — SUMINIT2 1.5e-323, MIN_M
4.4e-323, MAX_M 3e-323, MAXINIT9 3e-323, MEAN_M 1.6852792785155025e+199
(bits 6e756d70792e4c69 = ASCII 'numpy.Li'), plus two foreign-repr fails).
Census method: new always-on capped arms ([r136] SC121-GATE/SC121-FIRE,
TP-GATE/TP-FIRE — no env needed; a trace-armed run exercises a DIFFERENT
population, first-hand finding: trace-armed 15-run streak was fully clean
while untrace-armed failed 2/15).

ROOT (bytes-named): the garbage blocks are PyArray_Scalar-shaped 32-byte
allocs (w0=0x0 w8=0x0 — heads never typed on this image, the R106 census
posture) whose bytes numpy did NOT fully initialize: PyArray_Scalar copies
ONLY the elsize payload bytes to +0x10 (scalar_value); the +0x18/+0x20/
+0x28 words are UNINITIALIZED malloc memory (OS-fresh zero pages on
arena-fresh blocks = the healthy population; recycled blocks carry stale
previous-occupant bytes: small-int digits 0x3/0x6/0x9, string tails
'numpy.li'/'b.shape', freelist words). The R134 TINYPLAUS sigs decoded
those uninitialized NEIGHBOR words as answers (sig18b fired on every
garbage sample) and the sig10 neighbor-zero condition declined healthy
answers when neighbors were stale (the foreign-repr band).
CENSUS PROOF (every garbage fire carried the CORRECT answer at +0x10):
- run4: block data=0x4028000000000000 (12.0) answered 1.5e-323 from w20=0x3
- run15: data=0x3ff0000000000000 (1.0) answered 4.4e-323 from w20=0x9
- run27: data=0x4010000000000000 (4.0) answered 3e-323 from w20=0x6
- run68: data=0x4022000000000000 (9.0) answered 3e-323 from w20=0x6
The failure surface is non-stationary because malloc arena reuse depends
on per-run allocation/address history. Also named: r106 register declines
'ret minted (origin=new_handle)' for the tpmethod rets — the answer block
that crosses the guard is the INNER add.reduce marker seam's scalar, not
the tpmethod ret ([r136] R106-DECLINE/R106-MINTED census, capped arms).

## SECTION 2 — THE FIX (APX_CE_R136_TIGHTSIG, absent=>ON, =0 opts out)
V2 PAYLOAD-POSITION-ONLY DECODE in r134_tiny_plaus_decode (state.rs):
when tight, the tiny arm answers the +0x10 word ONLY when it decodes a
finite f64 (the bytes numpy itself copied — decode-by-shape, no synthesis,
declines byte-identical when the word is non-finite); the neighbor-position
sigs (sig18/sig18b/sig20/sig20b) and the sig10 neighbor-zero condition are
bypassed — they read uninitialized memory, the DNR-21 class hidden inside
TINYPLAUS. Gate helper r136_tight_sig_on() in chain_gates.rs. The loose
R134 posture stays reachable with APX_CE_R136_TIGHTSIG=0 (the A/B arm).
Also landed: always-on capped census arms (SC121-GATE/FIRE 24/12,
TP-GATE/FIRE 24/12, TP-V2 12, R106-DECLINE/MINTED 40) — the round's
evidence, zero-env.

## SECTION 3 — A/B (fresh binary, stock env + ANTIPTYHONY_PATH only, fenced)
- ON (absent): 100/100 EXACT (probe_r135ext, zero non-exact, zero rc!=0).
  Plus 160 further clean runs in the repro hunt (40 + 120 consecutive).
- OFF (=0, legacy R134 sigs): 88/100 — 12 fails incl. SUM_M 4.4e-323,
  MIN_M 6.74111711406201e+199, SUMINIT2 4.4e-323, SUM_M 3e-323,
  MININIT0 3.549475037070859e+180 — the R135 stock band reproduces.
- Delta: the fix eliminates the named garbage class at stock default.
Samples: .scratch/t5r136/fail_samples.json (pre-fix census), v2_on_200.json
(truncated 100), v2_off_100.json.

## SECTION 4 — THE FLIP EVALUATION (the compute flip on the branch tree)
Branch tree = cbe901515 (the R135 10-gate default-ON conversion, recovered
from d5f3c0e96 — main stays default-OFF) + 48f594681 (the V2 fix, default-ON
via absent=>ON).

STREAK (the honesty rule, letter AND substance): 12 consecutive fenced
zero-env stock runs, every op oracle-exact, ZERO garbage in ANY op (the
garbage scan covered denormal reprs e-32x, ASCII-magnitude floats e+19x/
e+2xx, foreign-object reprs — zero hits), zero rc!=0 (.scratch/t5r136/
streak.json). Plus the 100-run A/B ON arm at 100/100 and 160 further
clean runs — the longest observed clean run on any posture.

TRIPLE: absent == all-1 answers IDENTICAL (both oracle-exact); =0 (R136
gate off) reproduces the legacy band 88/100 — the gate is LIVE.

VERIFICATION TABLE (fresh release binary 48f594681, /Volumes/tmp/aptarget/
t5r136, mtime Dec 31 13:32+):
- 10 T5 suites SERIALIZED: addtype 10/10, npband 10/10, numpyexec 11/11,
  r50_slotwrap 11/11, r53_scalarmethod 11/11, r55_cpudispatch 10/10,
  r56_unionsub 12/12, r58_issubtype 11/11, r59_rewire 11/11, strdtype
  11/11 — 108/0, SUITE-BATTERY-FAIL=0, zero signal exits.
- dtypes band: product DTYPES-REGISTERED 17 == oracle /opt/homebrew/
  bin/python3.14 (3.14.7) 17.
- Stock NUMPY-OK 2.4.3 rc=0 (probe_gate, zero APX_CE_*).
- numpy .so sha256 700142acddf37729… pre+post unchanged.
- fmt clean (cargo fmt --all -- --check rc=0).

CLAIMED OP SET (oracle 3.14.7): SUM 10.0, MIN 1.0, MAX 4.0, MEAN 2.5,
DOT 11.0, KEEPDIMS ndarray (1,), PRODINIT1 24.0, SUMINIT2 12.0,
MININIT0 0.0, MAXINIT9 9.0 — all exact on every clean run.
MULREDUCE/PROD_M (no-initial) stay 0.0 = the named identity wall, NOT
claimed (unchanged).

## SECTION 5 — COMMITS (fix/t5-r136 only; nothing to main)
1. cbe901515 — the R135 flip conversion recovered (cherry-pick d5f3c0e96;
   the do-not-reland ledger is respected: main untouched, the conversion
   lives on the branch as the flip evaluation base).
2. 48f594681 — THE V2 TIGHTSIG FIX + the always-on census arms +
   gate_suites_r136.sh (fmt-clean, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag).

## SECTION 6 — NEXT ROUND (R137 entry)
1. The residual: a finite-f64 stale +0x10 word still answers garbage in
   principle (recycled block whose previous occupant left a plausible f64
   at +0x10) — none observed in 300+ V2 runs; if it ever fires, the fix
   is a numpy-side payload pin (r106-economy at the inner marker seam).
2. The int-band tiny scalars route through the same guard; V2 decodes
   int bits as f64 for descr<0x1000 blocks — not in the claimed band,
   worth its own census if int-band compute advances.
3. The flip decision itself stays with the OWNER (the R132-refused class
   is closed only by this round's evidence; the honesty-rule substance is
   now met on the branch tree).
