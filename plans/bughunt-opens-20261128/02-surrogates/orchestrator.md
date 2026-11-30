# 02-surrogates — orchestrator

Scope: B2 + F1 — the lone-surrogate undefined-behavior family. Both come
from one root: ap-parse/src/surrogates.rs builds Rust Strings from
lone-surrogate byte sequences via from_utf8_unchecked; every later
chars()/slice on that String is UB. Debug builds abort ("invalid value
for `char`" / "non-unwinding panic", rc -6); release builds may silently
corrupt. Known entry points: json.dumps('\ud800'), str.encode paths,
f"{x:\ud800>5}" (format.rs:85), codecs lookup arms, len(rf"\ud800")
(surrogates.rs:584 — fixed for the raw-fstring case in the wave, but the
underlying repr is still unsafe).

## Design requirement (the core decision)

Adopt a WTF-8-safe internal representation for strings that may contain
lone surrogates. Options to evaluate in the spike leaf:
(a) keep Rust String everywhere but store surrogates as their 3-byte
    WTF-8 encoding (CESU-8 style) and convert at syscalls;
(b) add a side-table of surrogate positions per string;
(c) escape to U+FFFD with a recorded divergence.
CPython round-trips lone surrogates through surrogatepass/surrogateescape;
the corpus needs at least json.dumps round-trip fidelity. Read
crates/ap-run/src/surrogates.rs and send_value.rs first — the wave already
added partial surrogate plumbing there.

## Leaf index

| Leaf | Finding | Est. context | Lane |
|---|---|---|---|
| 01-surrogate-repr-spike.md | design spike, no fix | ~80K | cargo |
| 02-surrogate-repr-land.md | B2 + F1 fix | ~110K | cargo (sequential after spike) |

This branch is SEQUENTIAL: spike first, then land. Do not parallelize.

## Dispatch protocol

Per master.md. The spike leaf produces a DESIGN note (no behavior change):
chosen representation, every touch point, migration order. The orchestrator
reviews the design against the constraint set (corpus byte-exactness,
json round-trip, format-path) BEFORE dispatching the land leaf. If the
spike concludes the migration exceeds one leaf, split the land leaf and
update this orchestrator.

## Completion Tracking Table

| Leaf | Status |
|---|---|
| 01-surrogate-repr-spike.md | PENDING |
| 02-surrogate-repr-land.md | PENDING |

## Integration Test Plan

Repro set (all must be CPython-exact after the land leaf):
- json.dumps('\ud800') -> '"\\ud800"' (currently aborts)
- '\ud800'.encode('utf-8', 'surrogatepass') -> b'\xed\xa0\x80'
- codecs.lookup('ascii').encode('\ud800', 'surrogatepass')
- f"{5:\ud800>5}" -> no abort (CPython raises UnicodeEncodeError at
  encode time — match CPython rc/message)
- len(rf"\ud800") -> 6 (already fixed; must stay fixed)
Regression: the full recheck1/recheck2 batteries; bughunt pins.


## Interface Contracts

- All leaves: differential pins vs CPython 3.14.7 (stdout + rc byte-exact), RED pre-fix / GREEN post-fix proven by revert.
- No leaf adds public APIs beyond those named in its tasks; cross-crate calls only through the functions named in each leaf's Interface contract section.
- Shared files between concurrent leaves are forbidden; the leaf index encodes ownership.


## Child Index

See the leaf index table in this document above — it is the authoritative child list with estimated context and lane assignments.


## Dispatch Protocol

Per master.md: isolation worktree .hermes/worktrees/bughunt-opens, lane table as above, leaves Do-NOT-commit, orchestrator reviews in-session and commits per leaf.


## Review Checklist

Per leaf, in-session (main model):
- [ ] Implementation matches the leaf's tasks and interface contract
- [ ] Differential pins RED/GREEN proven by revert
- [ ] No debug artifacts, TODOs, or placeholder values
- [ ] Batteries run: no NEW DIFF rows beyond the leaf's own finding
- [ ] Tracking table updated


## Coding Conventions

- Rust: match surrounding style; no new unsafe without a documented invariant; clippy-clean on touched files.
- Tests: differential pins in the bughunt_* suite style, byte-exact vs CPython 3.14.7.
- Comments explain WHY; cite finding IDs at fix sites.
- No debug eprintln in landed code.


## Test Gate

| Finding | Unit pin | Differential probe | Status |
|---|---|---|---|
| (bug-fix leaves: each leaf's own pin IS the gate, authored with the fix in one review) | leaf pin | recheck battery row | PENDING |
