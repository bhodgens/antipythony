Landed 2026-12-17 on branch stretch-ladder-202612 (leaf 02, commit dab15f07, merged c0e3d4dc; will reach main at campaign closeout).

## What shipped
- `crates/ap-pack/src/purity.rs`: `partition_pure(dir)` - per-dist purity partition reusing the existing check_pure/check_wheel_tags machinery; prunes native dists' owned entries in place, then RE-VALIDATES the remainder with the original all-or-nothing check_pure (unattributable natives and zero-pure trees still refuse whole -> C-07 never weakens).
- `crates/ap-cli/src/main.rs`: `add --pure` - on a mixed resolve, prints `APX-PURE-SKIP: <dist> (<reason>)` per native dist on stderr, stages the pure subset, filters lock pins + summary to actually-staged dists, exit 0. Without the flag the C-11 branch is byte-identical (pin asserts it).

## Gate evidence (run first-hand by the orchestrator, not leaf-claimed)
- `cargo test -p ap-cli --test gh440_add_pure`: 13 passed / 0 failed (5 new offline pins incl. byte-identical-no-flag + all-native-refusal).
- `cargo test -p ap-cli --test stdlib_modules_differential`: 60/0 (no trunk regression).
- `cargo fmt --check` clean; diff purity: exactly the 3 declared files.

## Real-uv proof (the issue's exact F-STAGE scenario)
```
$ antipythony add --pure pydantic        # (fresh `antipythony new` project, debug binary @ c0e3d4dc)
APX-PURE-SKIP: pydantic_core-2.50.5 (non-pure wheel tag `cp314-cp314-macosx_11_0_arm64`)
added pydantic (annotated-types==0.8.0, pydantic==2.14.4, typing-inspection==0.4.5, typing_extensions==4.16.0)
resolved with uv 0.11.29
```
No-flag `add pydantic` still refuses the whole resolve (existing diagnostic unchanged). Manual staging into $ANTIPTYHONY_CACHE is no longer needed for T3/T4 leaves.
