# T7 rich: byte-exact console render band (new stretch tier, owner ruling 2026-12-21)

Parent: #20. New stretch-ladder target. rich is already partially proven
(t3chat S5 renders a Panel; gh #468 landed for rich Text). This tier
widens it into a real gate. Value: rich stresses introspection
(inspect, traceback objects, unicodedata, dataclasses, operator,
itertools) through rendering paths that are fully deterministic when
pinned to a non-tty console with fixed width.

## Gate definition (GREEN)

GREEN = a fixed render corpus (tables, panels, markup, syntax
highlighting, progress bar frames at fixed ticks, pretty-printed
exceptions with tracebacks) renders byte-identical vs CPython 3.14 at
pinned console size (e.g. `Console(width=80, legacy_windows=False,
force_terminal=False, _environ={...})`), gated in CI:

1. Render corpus under `tests/` (10-20 fixed cases, no timing-dependent
   Live/animation frames - progress bars rendered at explicit steps).
2. Both arms byte-compared: stdout bytes + rc.
3. Exception rendering: rich.traceback.install() + a fixed raising
   script - traceback bytes identical (this band overlaps the gh #538
   traceback source-caret work in PR #560).

## Known walls to survey first

- inspect.getsource on runtime-defined objects (rich pretty uses it)
- unicodedata east-asian width faces (rich cell measuring)
- colorama/legacy-windows detection paths (pin the environment hard)
- functools.lru_cache introspection (__wrapped__ chains)

## Exit criterion

pytest differential suite green in CI on two consecutive main runs.
