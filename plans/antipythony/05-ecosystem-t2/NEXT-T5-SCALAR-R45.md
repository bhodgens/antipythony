# T5 SCALAR ROUND 45 — SESSION RECORD

Date: 2026-12-15 (MST). Worktree: **fix-t5-r45** branched at 2835d99a
(the R44 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned per-build
(/Volumes/tmp/aptarget/fx-t5r45). numpy .so sha256 **700142ac** stock
verified before AND after all runs (the site-packages tree untouched —
every face is on OUR side of the boundary).

VERDICT: **WALL ADVANCED — THE 14-ARG FACE LANDED, NEXT STOP NAMED.**
The R44 stop (`TypeError: function takes exactly 14 arguments (1 given)`)
is DEAD; the probe now dies at a NEW named non-signal stop:

    AttributeError: 'object' object has no attribute 'reduce'

3/3 release clean rc=0 AND 3/3 debug clean rc=0 (fresh mtime-verified
binaries both), deterministic text, no signal exit. Suites at baseline
(numpyexec 11/0, strdtype 11/0, addtype 10/0). NUMPY-PAST-CAPSULE True
throughout.

## THE PRODUCER (named, live-traced — NOT a new module_fn)

APX_CE_TRACE at the stop showed the last module_fn call
`_multiarray_umath.set_typeDict nargs=1` followed by the arity text.
Decisive trace (fmt + `__builtin_return_address(0)` dumped at the
mismatch raise inside the shim): lr decoded against the dladdr numpy
image base lands at **array_set_typeDict+0x28** — the instruction after
`adrp x1, "O:set_typeDict"` / `bl PyArg_ParseTuple`. THE FAILING FN WAS
set_typeDict ITSELF: its parse was being rejected by OUR shim.

Mach-O ground truth (stub-slot walk): the call is numpy's first
`__stubs` entry (vm 0x286f98), which lazy-binds **PyArg_ParseTuple** —
resolved to OUR exported shim.

## THE DEFECT (one line of fmt semantics)

The shim's `PyArg_ParseTuple` (and the shared `apx_parse_fmt` walker
behind ParseTupleAndKeywords/VaParse) computed the expected arity as
`strlen(fmt)`. CPython's getargs.c counts SPECIFIERS ONLY: everything
after the `:` (or `;`, or `$` keyword-only marker) is the FUNCTION-NAME
SUFFIX and never participates. numpy's set_typeDict passes
`"O:set_typeDict"` — ONE specifier in a 14-character string — so the
shim raised `function takes exactly 14 arguments (1 given)` on the
FIRST call of the numerictypes tail (numpy/_core/__init__.py:110,
`multiarray.set_typeDict(nt.sctypeDict)`).

Ground truth proven with a BUILT cc extension (the gh f6b48d67
discipline), /tmp/r45cc/probemod.so on live CPython 3.14.7:
`PyArg_ParseTuple("O:probe_parse")` accepts 0/2/3 args and rejects only
true specifier-count mismatches; the name suffix never counts.

## THE FIX

`apx_spec_count()` in apx_shim.c — a CPython-faithful fmt scanner:
- `:` `;` `$` terminate the fmt (name suffix / kwonly marker);
- `|` `(` `)` `!` `&` `,` space are markers/punctuation, not positions;
- `O!`/`O&` consume their trailing char as ONE unit;
- known specifier letters count one position each.
Both `PyArg_ParseTuple` and `apx_parse_fmt` now gate arity on
`apx_spec_count(fmt)`, and the shared walker steps the RAW fmt positions
while keeping args 1:1 with specifiers (markers advance fmt only),
with the O!/O& two-char unit parsed as one item. No unsafe added.

## WALL LEDGER THIS ROUND

TypeError function takes exactly 14 arguments (1 given) (R44 stop)
  -> set_typeDict("O:...") parses; the whole numerictypes tail passes
  -> AttributeError 'object' object has no attribute 'reduce'
     (CURRENT stop — the pickle __reduce__ band; numpy's
     _core/__init__ tail walks into a __reduce__-shaped consumer and
     our 'object' attr face declines it)

## R46 PRICED (the new wall)

The stop text names OUR attr face: an instance/class answered with type
name 'object' is asked for `reduce` and declines. Name the producer
first (the twice-validated rule): APX_CE_TRACE at the stop + the frame
locals probe (probe_frames.py pattern — the plain traceback shows only
`import numpy`, so use the `except` + `__traceback__` walker). Likely
families: pickle's copyreg/`__reduce_ex__` band reaching a foreign
'object'-typed block through our to_value/attr face. Candidates: a
missing `object.__reduce__` method-surface arm (dir()-diffable against
the oracle: CPython object HAS __reduce__/__reduce_ex__/__reduce_cy__)
or a descr/class face answering the wrong type name for a foreign
instance.

## GATE

- probe release **3/3 rc=0 clean** (NUMPY-FAIL AttributeError 'object'
  object has no attribute 'reduce'; NUMPY-PAST-CAPSULE True)
- probe debug **3/3 rc=0 clean** (same stop, same text; fresh debug
  binary mtime Dec 15 07:27 — the R44-paid debug debt stays paid)
- numpyexec **11 passed / 0 failed** (baseline)
- strdtype **11 passed / 0 failed** (baseline)
- addtype **10 passed / 0 failed** (baseline)
- numpy .so sha256 **700142ac** stock before AND after
- no zombie probes on the host during gates (swept)
- signal-exit rule: zero SIGSEGV/SIGBUS anywhere in the gate (every
  probe exited rc=0 with a NAMED Python-level stop)
