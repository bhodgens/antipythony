# Adversarial audit — stretch-ladder campaign fix commits (sl-audit lane)

Date: 2026-12-18. Reviewer posture: distrust subagent claims; every finding
live-probed against `/Volumes/tmp/aptarget/sl-verify/debug/antipythony`
(tip) and `/opt/homebrew/bin/python3.14` (oracle), provenance-checked
against the pre-campaign base `/Volumes/tmp/aptarget/docsperf/release/antipythony`
(ce85c1ef). READ-ONLY everywhere; zero builds run; zero repo edits.
Probe corpus: /tmp/auditx/*.py (p1–p5, q1–q5, r1–r5, s1–s6, t1–t6, v466/v468/v481).

## Commits reviewed (10 highest-blast-radius)

| Commit | Issue | What it touched | Verdict |
|---|---|---|---|
| dd62aac6 | #468 | attr_set MRO restructure (+390 classes.rs), descr deadlock, islice-None | deadlock fix sound; 1 dead-pin observation; kind-coverage gap REFUTED (t5) |
| fbfc35fe | #481 | super() ctx theft, LIFO pops, dict_keys arms, __reduce_ex__ | pops balanced; **dict_items/dict_values coverage gap** |
| 515a3f67 | #470 | NameSlots both tiers, None-allowlist flip | **CONFIRMED**: immutable-type set/del (issue-470-name-slot-del-immutable.md) |
| 7b48878a | #445 | __dict__ rebind family | **CONFIRMED x2**: user-class name-match reject; Module marker-arm evaporate |
| eeb66b83 | #467 | make_union_pub rewrite | **CONFIRMED x2**: None-collapse; __eq__ swallow |
| 091e10a9 | #455 | err-state instance carriage | sound on read; static observations only (C-probe blocked) |
| f6c1bdae | #451 | bc exc.tb 4 seams + fresh-cause | **CONFIRMED**: suppress_context default None vs False |
| bb0262bb | #450 | set-inplace family | all identity/type/message probes green; 1 cosmetic name-dialect |
| c290dcd9 | #462 | PyErr_PrintEx / weakdict tokens | sound; 1 static stale-ERRTB observation |
| 6499b59b | #458 | NameError.name face | .name rows green; UnboundLocalError misclass pre-existing at base (owned by #458 seam now) |

## CONFIRMED findings (issue drafts written)

1. **issue-union-none-collapse.md** (#467, MED) — `Union[None]` → raw
   `Value::None`, not NoneType: the single-arm collapse returns BEFORE the
   None→NoneType normalization stage. Live: tip `None` vs oracle
   `<class 'NoneType'>`; also `Union[None].__class__.__name__` = NoneType
   (should be `type`). Present on every post-#467 lane binary.
2. **issue-445-sn-name-match.md** (#445, MED, NEW regression introduced
   BY the fix) — readonly `__dict__` reject gated on bare name
   `"SimpleNamespace"`: a USER class with that name can no longer rebind
   (`AttributeError: readonly attribute` where oracle rebinds fine).
   Base fails differently (no rebind at all) → campaign-introduced.
3. **issue-470-name-slot-del-immutable.md** (#470, LOW-MED, fix-incomplete) —
   name-slot set lacks the heap-type gate (`int.__name__='x'` silently
   "succeeds" vs oracle TypeError immutable type) and the del arm was
   never aligned (AttributeError/mint-name vs TypeError/live-name).
4. **issue-467-eq-swallow.md** (#467, MED-LOW) — dedup pass
   `compare_values_pub(...).unwrap_or(false)` swallows a member `__eq__`
   raise; oracle propagates ValueError out of `Union[int, Weird()]`.
   Base diverged too but never CALLED __eq__; #467 added call+swallow.
5. **issue-451-suppress-default-none.md** (#451 seam-4, LOW-MED,
   ineffective-fix on a touched arm) — `e.__suppress_context__` default
   None; CPython is False. The commit message states "Default to None
   (CPython: unchained exc)" — the documented default is wrong.
6. **issue-445-module-marker-evaporate.md** (#445 partial coverage, LOW-MED) —
   `object.__setattr__(module, '__dict__', d)` still stores-into-attrs and
   evaporates; direct `m.__dict__ = d` raises correctly. Two routes,
   one fixed (guard class 12).

### Coverage-gap finding (folded into #481 row, not drafted separately)
#481 added `dict|dict_keys`, `dict_keys|dict`, `dict_keys-set` arms but
siblings still fail on tip while oracle succeeds: `{9} | d.items()`,
`d.items() | {9}`, `{9} - d.items()`, `d | d.items()`, `d.keys() | d.items()`
(t6.py; identical bytes at base → pre-existing, same defect family,
partial-coverage class). Worth a one-row issue follow-up.

## Live probe verdicts — hypotheses tested

| # | Hypothesis | Method | Verdict |
|---|---|---|---|
| 1 | #468 DESC_RAISE thread-local mark leaks into a later unrelated same-name miss | p1.py: property-raise + __getattr__ fallback, then B().x, then getattr default | **REFUTED** — fresh-lookup clear at instance_attr top works byte-exact |
| 2 | #468 islice None-step arm maps to 1, pin expects raise (drafting thought) | iso.py live both sides | **REFUTED** — oracle also returns [2,3]; pin's try/except leg is dead code, not a bug |
| 3 | #468 fix-incomplete: a descr_kind lock still held across an accessor call somewhere (deadlock class partial coverage) | grep all 14 descr_kind lock sites; checked temporaries in `matches!` conditions (classes.rs:5867 is_prop) | **REFUTED** — the :5867 guard's lock drops at end of `if` condition (temporary lifetime); no lock reaches a call |
| 4 | #470 slot intercept bypasses user metaclass __setattr__ | p2b/p2c vs base | **REFUTED as NEW** — base already ignores metaclass __setattr__ for ALL class writes (p2c silent at base too); pre-existing engine gap, not a #470 regression |
| 5 | #470 set/del on immutable types | s5.py/p3.py vs base | **CONFIRMED** → draft 3 |
| 6 | #470 None-allowlist flip serves wrong members | r4.py (getstate/init_subclass/dict/annotate) | **REFUTED** — allowlist membership matches CPython dir(None); only the marker repr text differs (documented dialect) |
| 7 | #445 dict-subclass rebind identity divergence | q1.py (write-through, k/z visibility, slots-class, del) | **REFUTED as beyond disclosed** — the accepted divergence is exactly `a.__dict__ is d`; all functional rows byte-exact |
| 8 | #445 SimpleNamespace name-match | p4b.py tip vs base vs oracle | **CONFIRMED** → draft 2 |
| 9 | #445 module marker-arm parity | t1.py | **CONFIRMED** → draft 6 |
| 10 | #467 None-collapse ordering | q3/q4/u1 across 6 binaries | **CONFIRMED** → draft 1 |
| 11 | #467 dedup __eq__ swallow | s3/s6.py | **CONFIRMED** → draft 4 |
| 12 | #450 frozenset id payload-pointer aliasing (Set/Frozen share one PySet) | s2.py: distinct ids, stability after source mutation, frozenset(f) is f | **REFUTED** — all four rows byte-exact |
| 13 | #450 aug-assign identity/aliasing | p5.py + ior.py (x\|=y same-object, b=a alias, snapshot x\|=x) | **REFUTED** (behavioral); cosmetic: `set \|= iterable` names receiver 'object' vs 'set' in TypeError and is not LHS-driven (base named it too; pre-existing) |
| 14 | #451 suppress_context default | s1.py | **CONFIRMED** → draft 5 |
| 15 | #451 raise_from same_exception identity guard mis-merges | r1.py chain rows + s1 chained | **REFUTED** — chained sections/notes byte-exact |
| 16 | #455 err-park leak: parked instance survives into a later string error | code read: err_set writes fresh ErrState (instance: None); err_clear resets whole struct; err_take drops instance on pair-face consumers | **REFUTED on the read path** — every re-set clears by construction. Residual risk (handle held by ERR after errtb_restore + early-return) not live-reachable without the C probe (blocked) |
| 17 | #462 PyErr_PrintEx consumes S0 only; rich ERRTB can stay set while PyErr_Occurred()=NULL | static read (state.rs:3499, exports_errtb.rs) | **OBSERVATION (static-only)** — next errtb_take self-heals ("S0 clear: stale rich state is meaningless"); PrintEx should probably route errtb_take() instead of err_take(). No live repro: build-ext compile probe was DENIED by the user gate |
| 18 | #481 super_stack LIFO pop balance | diff read of all 3 exits (bind-`?` before any push: clean; yield-lambda pops staged/ctx/sentinel in LIFO; normal exit same) + q1.py ladder depth 1–2 with call-expr defaults | **REFUTED** — balanced on every path I could enumerate; tip ladders byte-exact |
| 19 | #481 reduce_ex slot partition vs SLOT_STORAGE (dict-with-slots-base class) | diff read + p5.py copy rows green | **FLAG, unproven** — has-dict branch emits (dict, slotstate) but slot values under #445's layout live in SLOT_STORAGE for dict-classes; mixed-class rows were not in the pin set. Needs a copy.copy(pydantic.FieldInfo-subclass-with-base-dict) probe in the next lane |

## Vacuity checks (3 differential suites vs pre-fix base ce85c1ef)

| Suite (commit) | Claimed pre-fix failure | Base binary live result | Verdict |
|---|---|---|---|
| add_note (c9e883f9 #466) | AttributeError: no add_note | BASE: `AttributeError: 'ValueError' object has no attribute 'add_note'` rc=1 | **NON-VACUOUS** ✓ |
| proptype_slots (dd62aac6 #468) | property set on slots rejected; del-unset wrong args | BASE: `REJECTED: 'P1' object has no attribute 'x' and no __dict__...`; del args = quoted sentence vs oracle `('b',)` | **NON-VACUOUS** ✓ (both rows) |
| super_depth (fbfc35fe #481) | depth≥1 call-expr-defaults → RuntimeError | BASE: `RuntimeError: super(): no arguments` rc=1; oracle+tip pass | **NON-VACUOUS** ✓ |

All three pins bite on the old base binary — no vacuous pins found.

## Disclosure ledger (what was NOT done)
- C-side battery probes (ceexc.c dual-arm, weakdict) NOT run: the
  build-ext compile invocation was denied by the user approval gate.
  #455/#462 C-route findings are therefore static-analysis only, marked
  OBSERVATION, not CONFIRMED-BUG.
- #469 (attrs faces), #454 kwargs, #475/#476/#477/#480 export faces:
  covered by the ten-commit reading only where they intersect (#469 FLIP
  verified live in r-rows; export-face Opaque/Value kind arms reviewed at
  the is_settable_descriptor / entry_is_member_descriptor level only).
- Mixed reduce_ex (flag #19) not priced with a live probe.
- No builds, no repo writes, no commits; deliverables live in
  /Users/caimlas/git/antipythony/.scratch/audit/ (untracked).

## Issue drafts
- .scratch/audit/issue-union-none-collapse.md
- .scratch/audit/issue-445-sn-name-match.md
- .scratch/audit/issue-470-name-slot-del-immutable.md
- .scratch/audit/issue-467-eq-swallow.md
- .scratch/audit/issue-451-suppress-default-none.md
- .scratch/audit/issue-445-module-marker-evaporate.md
