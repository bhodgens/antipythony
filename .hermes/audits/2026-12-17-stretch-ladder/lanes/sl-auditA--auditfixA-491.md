# gh #491 — Optional[X] == Union[X, None] cross-mint equality — CLOSED by lane sl-auditA (folded into #484/#485)

## Status
Fixed-in-lane (no separate engine edit was needed): the #484 arm
normalization + #485 dedup/compare work in `make_union_pub` /
`user_compare_value` restores the cross-mint equality. Verified by
A/B on the same tree: pre-fix tip debug binary
(`/Volumes/tmp/aptarget/sl-verify/debug/ap-run-eval`, tip a85f93c7)
answers False, lane binary answers True, oracle True.

Mechanism (measured, not assumed): the #467 union-eq early-return in
`eval_compare_body` compares `slice_parts` elementwise through
`compare_values_pub(...).unwrap_or(false)`. The Optional-minted marker
carries an arm set the raw compare could never match (its None arm shape
vs the marker's NoneType-normalized face), and the `.unwrap_or(false)`
swallowed the disagreement into a hard False once the early-return fired.
With #484 normalizing None->NoneType ARMS AT ENTRY (both mint paths now
carry identical type faces) and #485 propagating (not discarding) the
element-compare results, the elementwise walk matches and the early
return answers True. `y==z` (Union-mint vs PEP-604) was already True
pre-fix, consistent with the same-park-shape analysis in the issue.

## Pins added
`crates/ap-run/tests/union_fwdref_differential.rs`:
- **t10_optional_vs_union_cross_mint_equality** (new):
  `Optional[int] == Union[int, None]` both operand orders,
  Optional-vs-`int|None`, user-class cross-mint rows
  (`Union[C, None] == Optional[C]`), `Optional[Optional[int]]`,
  same-mint sanity, args identity, origin identity, repr equality,
  neq rows, get_args, isinstance on both mints. All RED on tip
  pre-fix except the same-path rows; GREEN on the lane binary vs
  live 3.14.7.

## Corpus proof (live runner, this tree)
- `antipythony run tests/corpus/stdlib/s026_typing_runtime.py`
  (release bins, same machine): pre-fix tip line 2 =
  `int | str int | None False`, lane = `True`, oracle = `True`;
  full stdout diff lane-vs-oracle EMPTY.
- ap-conform stdlib leg (`--corpus tests/corpus/stdlib/*.py`):
  pre-fix 49/55 (6 red) -> lane 50/55 (5 red). FIXED: only
  s026_typing_runtime.py. Shared pre-existing reds unchanged
  (s016_collections_abc_isinstance, s025_dataclasses_fields,
  s036_struct_heapq_bisect, s047_importlib_basics,
  tb001_traceback_frame_shapes).
- ap-conform FULL corpus (412 cases): 391 -> 392 passed,
  NEW reds: NONE (set-diff on red case paths).
  (Parent's 244/257 scope did not reproduce here — this tree's
  corpus dir yields 412 total / 336 non-wasm / 55 stdlib; the
  +1-s026 delta and zero-new-reds property hold regardless of
  which subset defines the 257.)

## Note on hash (out of lane, pre-existing)
`hash(Optional[int]) == hash(Union[int, None])` is False on BOTH the
lane binary and pre-fix tip (oracle True). Hashing of marker shapes is
not part of #491's equality symptom; suggest tracking separately.
