# M3 generator-hygiene probe note (2026-11-28)

## Finding
/tmp/m3_gen_hyg.py shape 1 (`yield 1` then `raise ValueError` inside a
generator, pulled via bare next()) diverges under ap-run-probe BUT is
byte-clean under the release antipythony tree-walker. The divergence
exists on the BASE tree too (verified with the hygiene changes stashed:
same StopIteration-swallow). NOT introduced by the L10 sweep.

## Shape
```
def g1():
    yield 1
    raise ValueError("boom")
it = g1(); print(next(it)); next(it)
```
ap-run-probe: the raise is swallowed as exhaustion (StopIteration surfaces
at the try site, unraisable). antipythony CLI (same tree, same code,
tree-walker): "g1: boom" + exhaustion — correct vs CPython.

## Difference
The CLI runs the module on a 256MB-stack thread with default tier;
ap-run-probe runs it with the same run_module seam. Same code path
supposedly — the divergence is real but pre-existing. All OTHER 12 shapes
(close mid-stream, abandon+gc, nested relay, throw late/fresh/pre-start)
are diff-clean on BOTH binaries post-L10.

## Disposition
L10 evidence = the 12 clean shapes + the release-binary full-probe run
(clean). The g1 shape is filed as a pre-existing ap-run-probe generator
raise relay gap for the generators owner — not an M3 gate item.
