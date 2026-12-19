Landed 2026-12-17 on branch stretch-ladder-202612 (commit on sl/w7-importlib-offbyone, merged 29d2c2b9; reaches main at campaign closeout).

## Fix
crates/ap-run/src/builtins_modules.rs call_importlib relative arm now replicates `_bootstrap._resolve_name` exactly: `package.rsplit('.', level - 1)` semantics via bounded rfind-trim (Rust str::rsplit lacks maxsplit), beyond-top-level check = bits_len < level, base = trimmed prefix + tail, TypeError interpolates the real name. Positional/keyword package acceptance preserved.

## Evidence (orchestrator-verified first-hand + leaf-run battery)
- New pin: crates/ap-run/tests/import_relative_levels_differential.rs - live-spawn CPython 3.14.7 differential, levels 1-4 x package depths 1-3 x {leaf, bare-package} + keyword + missing-package = 26 stdout lines byte-exact. RED on pre-fix (16/26 divergent cells incl. the wrong beyond-top-level boundary + truncated TypeError), GREEN post-fix. Orchestrator re-ran: 9 passed / 0 failed.
- ap-run lib 37/0; ap-cli stdlib_modules_differential 60/0; seam neighbors import_differential 15/0 + import_guard_differential 17/0; cargo fmt clean.
- p_off.py on the fixed release binary vs t4prep site-packages: diff clean vs oracle (B -> anyio.abc._streams, C -> anyio._core).

## Consequence
T4 stage ladder unblocked through the anyio band; leaf-05 gate re-run scheduled after gh #438 stage-1 lands (the fastapi S1 stop moves to the pydantic_core seam).