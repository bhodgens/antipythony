# NEXT-T5-SCALAR-R19 — the AddCastingImplementation __common dedupe stop
# DECODED PAST THE R18 DOC: the raise was our OWN -1 error rc misread as a
# cache HIT (the cbz polarity the R18 doc had inverted). THE FACE: Contains
# null/non-dict receiver -> MISS (0). GATE MET: probe rc=0 3/3 past the
# dedupe stop ("A cast was already added" is GONE); new classified stop =
# the SetItem 2722 SystemError (numpy's lazy PyDict_New path re-zeroes the
# __common anchor mid-exec). Suites all >= baseline.

Date: 2026-12-07. Branch fix-t5-r19 @ 7185347d (worktree
~/.git/worktrees/fix-t5-r19, .cargo/config.toml pinned to target-r19, off
the fix-189 tip incl. the R18 doc).

## THE DECODE (objdump ground truth, this round)

- e8cfc `cbz w0, 0xe8d8c`: Contains==0 (MISS) branches to the REGISTER
  path (e8d9c PyDict_SetItem + the impl+0x60 store at e8e20); the
  FALL-THROUGH (w0 != 0 — a HIT **or an ERROR -1**) loads
  _PyExc_RuntimeError (GOT slot 0x2f00c8) and raises the "A cast was
  already added for %S -> %S" PyErr_Format at e8dd8. The R18 doc had the
  arms backwards (it read the miss as the raise).
- Live trace (APX_CE_TRACE + Contains/SetItem prints): the dedupe band
  (0x400-strided impl descrs, ob_type = the PyArrayDTypeMeta_Type
  static) runs 13 identical MISS->SetItem passes — identity was NEVER
  the miss (the R18 "identity economy" hypothesis and the priced
  pair-registry token bridge were DROPPED: the bridge module was built,
  shown dead by the trace, and deleted).
- The FATAL call: `Contains rc=-1: dict_of(mp=0x0)` — numpy's own lazy
  PyDict_New path (prime_global_pytype_to_type_dict d4618: adrp
  0x32c000+0x9c8 — the SAME __common word we anchor at base+0x32c9c8)
  re-zeroes/overwrites the anchor mid-exec, so the final pass's Contains
  arrives with a NULL receiver. Our old bad_internal(-1) was read by the
  cbz as a HIT -> the raise. THE R18 STOP'S TRUE MECHANISM.

## FACE 1 — Contains null/non-dict receiver -> MISS (0)

exports_containers.rs PyDict_Contains: dict_of(mp)==None (mp NULL or not
a dict block) answers 0; an unconsummated key handle (to_value None)
answers 0; an unhashable key answers 0. Every -1 error rc was numpy-
visible as a false HIT under the cbz polarity. The dedupe stop is GONE
3/3 rc=0.

## FACE 2 — TRIED AND REVERTED (the A/B ruling)

SetItem null-receiver silent-drop (answering 0 instead of the 2722
bad_internal): the exec flow then advances INTO the SCALAR-CTOR band
with UNMINTED callables (GATE0 minted=false ob_type=0x0) and
Bus-errors there (rc=138 2/3 + rc=139 1/3 — the signal-exit face rule).
REVERTED. The 2722 SystemError stop is the R19 gate's clean-rc successor
(next leaf: re-arm the __common anchor at the SetItem seam, or serve
numpy's lazy dict path a fresh dict block there).

## PRICED AND DROPPED

The casting-impl pair-registry identity bridge (exports_casting.rs:
(from,to) descr pair -> one process-lifetime token; Contains/SetItem/
GetItemRef consult the registry before the generic conversion) — built
and shown DEAD by the live trace (13 clean MISS->SetItem passes before
the fatal null-receiver call). Deleted; the R18 en-route faces
(identity-cached shell token, walk_descr face, from_value reverse arm)
stay — harmless, and the shells' identity economy still serves the
repr/%S walks.

## GATE (CARGO_TARGET_DIR=<abs worktree>/target-r19 for the test child;
env -u for the release builds; mtime-verified)

- Probe (/tmp/t5r19_cause.py, release): rc=0 3/3 — ADVANCE. New
  classified stop: `SystemError: Objects/dictobject.c:2722: bad argument
  to internal function` (exec slot -1, clean rc=0 3/3).
- Suites: strdtype 11/0, addtype 10/0, numpyexec 11/0, numpy189 11/0,
  detach 10/0, values 53/53 (ap-conform corpus, all rc=0) — ALL >=
  baseline.
- NOTE (test infra, pre-existing): the helper_bin target_root fallback
  names `target-0304c` while the worktree config redirects to
  `target-r19`; without an absolute CARGO_TARGET_DIR the numpy189 family
  test ENOENTs spawning `antipythony build-ext` (10/1 with a spawn
  panic, NOT a behavioral failure). Run the suites with the absolute
  target dir (the R18 convention).
- exports_containers.rs tuple regions untouched (only PyDict_SetItem /
  PyDict_Contains / PyDict_SetDefaultRef bodies).
- t5_release_chain_smoke EXCLUDED (pre-existing SEGV, R18 A/B-proven).

## NEXT (R20)

The 2722 stop: numpy's `__prime_global_pytype_to_type_dict` (d460c)
SetItems (key, dtypes) into the __common dict at d4630/d464c (more pairs
follow) — its lazy PyDict_New path (or a PyDict_Clear) re-zeroes the
anchor word mid-exec. Price: re-anchor the cache word at every
SetItem-receiver miss (the SetItem seam — our own export sees the NULL
receiver first), or serve the lazy path a fresh dict block so the anchor
never dies. Then the SCALAR-CTOR band behind it (the FACE-2 A/B showed
unminted callables reaching the ctor — the guard drop order matters).

## FILES

- crates/ap-ce/src/exports_containers.rs (Contains receiver/key/hash ->
  MISS faces; SetItem + SetDefaultRef A/B ruling comments)
- crates/ap-ce/src/state.rs (the anchor-seam polarity comment; the true
  mechanism recorded where the R18 bridge prose stood)
- .cargo/config.toml (target-r19)
