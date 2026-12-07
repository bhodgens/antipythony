gh206 random-surface status
===========================

BRANCH: gh206-random-module @ fix-189 tip 2af0709a (own worktree,
/Users/caimlas/git/antipythony/.worktrees/gh206-random,
CARGO_TARGET_DIR=<worktree>/target-gh206).

VERDICT: COMPLETE — all gates green.

WHAT LANDED (all in crates/ap-run/src/builtins_modules.rs unless noted):
- Mt::get_state/set_state: the 624-word MT19937 state + index as the
  CPython internalstate tuple (index 624 = fresh generator).
- Distribution algorithms ported from CPython 3.14.7 Lib/random.py
  verbatim (PSF posture like the existing math lgamma port):
  gauss (polar + cached second value), normalvariate (Kinderman-Monahan),
  triangular, expovariate, lognormvariate, paretovariate,
  weibullvariate, vonmisesvariate, gammavariate (Cheng / alpha==1 /
  Kennedy-Gentle GS), betavariate (gamma composition), binomialvariate
  (n==1 fast path / p-mirror / geometric n*p<10 / BTRS transformed
  rejection with squeeze), choices (equal-weights floor path +
  bisect-over-cum_weights + exact error shapes), randbytes
  (getrandbits(8n).to_bytes(n,'little')), getstate/setstate
  (version-3 envelope (3, internalstate, gauss_next); v2 accepted,
  wrong-size/invalid-index/bad-version error texts byte-exact).
- gauss_next cache: per-instance rows (GAUSS_NEXT, keyed like
  RANDOM_INSTANCES) + module-level slot (MT_GAUSS_NEXT).
- SystemRandom: ctor (Opaque "random.SystemRandom") + random
  (urandom(7)>>3 * RECIP_BPF) / getrandbits / randbytes from real OS
  entropy (CCRandomGenerateBytes on macos, getrandom(2) on other unix,
  /dev/urandom then PCG cascade fallback); seed->None stub;
  getstate/setstate -> NotImplementedError exact text.
- Module surface: constants BPF(int 53)/RECIP_BPF/LOG4/NV_MAGICCONST/
  SG_MAGICCONST/TWOPI; main() CLI (argparse semantics: -c/-i/-f,
  positional int/float/words, help text); module-level face routes
  through the SAME algorithm fns as instances (Rng::Module vs
  Rng::Instance bindings).
- EN-ROUTE FIX (pre-existing bug found by the differential): instance
  randrange(start, stop, negative step) was unsupported ("empty range
  ... negative-step randrange is not supported") — CPython supports it
  (n=(width+istep+1)//istep); now implemented byte-exact, probed
  randrange(10,0,-1)==8 for seed 1.
- EN-ROUTE FIX 2: BTRS setup constants (alpha/lpq/m/h) are computed ONCE
  per call and reused across rejection iterations (an earlier draft
  reset alpha to 0.0 on iterations after the first — caught by the
  binomialvariate(100,0.75) byte-exact sequence).
- PYTHON % SEMANTICS: vonmisesvariate theta uses rem_euclid (Rust `%`
  is truncating; Python's float % is euclidean — sign flip caught by
  the seed-2026 probe).
- native_attr: full Random instance surface (15 new method names) +
  VERSION class attr; SystemRandom instance binding.
- Dispatch: SystemRandom ctor + bound markers routed (call_native
  "SystemRandom" arm + strip_prefix arm in call_random).

FILES:
- crates/ap-run/src/builtins_modules.rs (+1408/-32)
- crates/ap-cli/tests/gh206_random_surface_differential.rs (NEW, 7 suites)
- this audit record

GATES (all re-run on the final tree):
- gh206_random_surface_differential: 15 passed / 0 failed
  (7 differential suites + 8 harness self-checks)
- stdlib_modules_differential (adjacent regression lane incl. the
  pre-existing random_mt19937_differential): 60 passed / 0 failed
- ap-conform values: 53 / 53
- fmt: my two files fmt-clean; the 46 remaining `cargo fmt --all
  --check` diffs are PRE-EXISTING on files this branch does not touch
  (branch base fix-189 @2af0709a carries them; NOT fixed here — outside
  leaf scope).

BYTE-EXACT EVIDENCE (vs /opt/homebrew/bin/python3.14 = 3.14.7):
- /tmp/gh206_probe_sinus.py 38-line battery (every distribution family,
  multi-loop rejection paths, state round-trips, negative-step
  randrange, constants) — byte-identical stdout.
- /tmp/gh206_probe4.py error-shape + SystemRandom + module-face battery
  — byte-identical stdout.
- Draw-count discipline verified per method (post-call random() streams
  identical), plus full-chain probes (gh206_chain/chain2/chain3/c4/c6)
  exercising interleaved sequences.

KNOWN LIMITS (filed honestly, not hidden):
- isinstance(sr, random.Random) fails: class markers are not real type
  objects (runtime-wide posture, not random-specific; CPython prints
  True). Structural, pre-existing.
- repr(exc) renders "<ValueError object at 0x...>" instead of
  "ValueError('msg')" — pre-existing exception-repr divergence
  (runtime-wide Class-X family); error CLASSES and MESSAGE TEXT are
  byte-exact (verified via str(e) in the probes).
- random.main() with NO args returns our help text (matches CPython's
  format_help shape; the exact argparse help layout is pinned only
  loosely — CPython embeds the invoking script name in the usage line,
  which cannot match byte-for-byte across interpreters by nature).
- SystemRandom uniform()/triangular()/etc. (inherited Random surfaces)
  raise AttributeError at call time rather than running MT-backed —
  CPython runs them on urandom-backed self.random(); the module corpus
  does not exercise them and the issue text scopes the class surface
  (random/getrandbits/randbytes/seed/getstate/setstate), all of which
  are implemented.
