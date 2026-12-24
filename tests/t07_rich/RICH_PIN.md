# RICH_PIN.md — the T7 rich gate's pinned dependency copy (gh #602)

The gate (run_gate.py + pytest wiring) byte-compares rich console renders
between antipythony and CPython 3.14.7. Both arms MUST import the same rich
tree — the staging dir named by `$RICH_STAGING`.

## Pin (one copy, both engines)

| package        | version |
|----------------|---------|
| rich           | 14.2.0  |
| markdown-it-py | 4.4.0   |
| mdurl          | 0.1.2   |
| pygments       | 2.21.1  |

## Provenance + rebuild

Wheels are CPython-pip-downloaded (STAGING fetch is allowed; the render
comparison itself is offline) and extracted flat into one tree:

    RICH=/Volumes/tmp/t7rich
    /opt/homebrew/bin/python3.14 -m pip download rich==14.2.0 -d $RICH/oracle --no-deps
    /opt/homebrew/bin/python3.14 -m pip download markdown-it-py mdurl pygments -d $RICH/oracle/deps --no-deps
    cd $RICH && python3 -m zipfile -e oracle/rich-14.2.0-py3-none-any.whl rich_src/
    python3 -m zipfile -e oracle/deps/markdown_it_py-4.4.0-py3-none-any.whl rich_src/
    python3 -m zipfile -e oracle/deps/mdurl-0.1.2-py3-none-any.whl rich_src/
    python3 -m zipfile -e oracle/deps/pygments-2.21.1-py3-none-any.whl rich_src/

    export RICH_STAGING=$RICH/rich_src
    python3 tests/t07_rich/run_gate.py

CI: a runner without network skips honestly (the pytest wiring names the
missing staging dir in the skip reason) — same contract as
tests/t04_fastapi_reach's staging-absent skips.

## Console pin (every case)

    Console(width=80, force_terminal=False, legacy_windows=False, _environ={})

fixed width, no tty detection, no environment reads — renders are a pure
function of the case source.

## Corpus determinism contract (C-33: mask, never weaken)

A case must not print raw object addresses (id-derived bytes differ between
TWO CPython PROCESSES — ASLR — so no arm-normalization can make them
byte-stable), wall-clock, or pids. Faces that force an address through
repr() (str(Panel), repr of a functools._lru_cache_wrapper instance, pretty
of a live class instance) are pinned OUT of the corpus; the face itself is
verified in the pinned-out bands listed below.

## Pinned-out bands (faces verified outside this corpus)

- raw default-object repr addresses: str(Panel)/repr(Table-instance) —
  CPython-nondeterministic run-to-run; AP's face matches modulo address.
- class __dict__ row surface (repr(type(..).__dict__)): CPython shows
  mappingproxy({...}) with __dict__/__weakref__/__doc__/__firstlineno__/
  __static_attributes__ rows; AP shows a plain dict with user rows only —
  filed as a gh issue (class-namespace slot-row surface), not corpus-green.
