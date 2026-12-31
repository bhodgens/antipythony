# gh #266 gate delta, part 2 — stdlib_modules random.seed

stdlib_modules_differential: 59 passed / 1 failed (random_mt19937_differential)
on BOTH the fix tree (fix-266-getunhashable) and the pristine baseline
f1805ebf (fresh /tmp/fix266-baseline-t target dir, both debug + release
binaries probed live).

Live probe on BOTH trees' release binaries:
  `import random; hasattr(random,'seed')` -> False (also randint, main)

So `random.seed` is missing at f1805ebf already — the f1805ebf
wholesale-augment repair (tempfile removed from early-serve, flows through
wholesale augment "like shutil/random") is not delivering the random face's
seed/randint attrs on THIS host. This is a f1805ebf regression class bug
(the commit's own caution: "verify each module's flagship attr on a freshly
built binary" — `random.main` is the documented flagship, and it is False),
pre-existing relative to gh #266 and NOT touched by this fix (gh #266
touches only the d.get dispatch routes).

Gate accounting for gh #266: stdlib_modules 59/60 (baseline-identical),
the 60th (random_mt19937) blocked upstream by f1805ebf's random face.
Flagged for the orchestrator: f1805ebf likely broke vendored-random
wholesale on this host; needs its own leaf.
