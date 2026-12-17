# Stretch-ladder campaign scope register (2026-12-17)

Tree: `plans/stretch-ladder-202612/` (branch `stretch-ladder-202612` in
`/Volumes/tmp/apwt/stretch-ladder`, base `ce85c1ef` = origin/main at survey
freeze). Mission: close the gh #20 epic's child set so T3/T4/T5 move from
REACH/walls-mapped to GREEN gates. Owner directive 2026-12-17 "start working
through this task list using 2+ subagents at all times" + "completion of scope
of work" = full-tree execution mandate AND the GO ruling for owner-gated
items inside this scope. Never touches anything marked owner-gated OUTSIDE
this scope (#436 R52 pricing stays owner-gated - different campaign).

## IN FLIGHT (wave 1, dispatch deleg_dd4592dc)

| Lane | Leaf | Deliverable |
| --- | --- | --- |
| sa-0-d61d393b | sl-shim: gh #438 stages 0+1 (version pin + pure-py restructure) | t3chat/fastapi past version gate |
| sa-1-82324b5f | sl-t5pre: gh #442 verify-first | t5-prewalls-verdict.md |
| sa-2-a6b15199 | sl-s2verify: S2 pure-py-shim score + #445 minimal repro | s2-dataclass-verify.md |

Build lane: /Volumes/tmp/aptarget/sl-wave1 (exclusive cargo, .lane.lock protocol), trunk release build in flight (proc_63542d62a587).

## CLOSED THIS TURN (2026-12-17 triage)

- gh #443 closed (re-score verdict banked).
- gh #439 band CLOSED-as-landed, retitled to residual semantics slices.
- New issues filed + wired under #20: #444 (PyInit multiphase - T5 head wall), #445 (dataclass field-loss - T3 S5), #446 (httpx url repr - minor).
- Epic gh #20 re-ordered per new dependency map (comment 7800589778).

## QUEUED (dispatch-ready; NEW dependency order per gh #20)

1. L-437: interp from-import consults module `__getattr__` post-sys.modules
   (F-STRUCT-1) - engine leaf, gates T3 S2 + T4 import face.
2. L-443b: t3chat S3/S5 verdict -> either close #443 with evidence or file
   survivor fix leaves (from wave-0 measurement).
3. L-440: ap-cli `add --pure` staging seam (C-07 preserved).
4. L-438: real pydantic_core shim band 1 (import face: __version__ +
   getattr-loop surface) - depends on L-437 for the BaseModel proof.
5. L-438b: pydantic_core shim band 2 (validator hot path: SchemaValidator/
   validate_python/ValidationError.errors) - makes BaseModel usable, gates
   T4 fully.
6. L-441: traceback library-frame attribution fix (pins as gate).
7. L-442: T5 pre-walls - typing-surface hang + importlib degradation
   re-verify first (numpy rounds may have absorbed them), fix survivors.
8. L-439-S2a: Py_buffer struct + getbuffer/releasebuffer slot plumbing.
9. L-439-S2b: capsule + PyStructSequence faces.
10. L-439-S2c: weakref C face + watchers (torch-ordered per survey).
11. Integration: T3 chat-turn gate re-run (t3chat full S0-S5 green),
    T4 fastapi GET-route driver green, corpus + battery gates.

## BLOCKED-ON-USER

None inside this scope. (#436 T5-R52 pricing and gh #19's T121 re-baseline
ruling stay owner-gated - out of scope, do not absorb.)

## DOCUMENTED-ENVELOPE LIMITATIONS

- One heavy cargo lane at a time on this host (fleet policy): impl leaves
  serialize builds even when files are disjoint; the tree encodes build-lane
  handoff in the dispatch protocol.
- /Volumes/tmp at 70% - consumed-leaf aptarget dirs get disposed per wave
  (disk rule); bench-time leaves wait for load < 6.
- T5 torch-chain full closure (47+23 symbol delta) exceeds this tree; the
  tree ships S2 band slices + the T3/T4 gates, and leaves T5 final pricing
  on gh #439's successor comments (honest partial = acceptable completion).
