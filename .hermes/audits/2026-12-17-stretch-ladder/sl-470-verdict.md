# Leaf sl-470 verdict — gh #470 TypedDict-in-union member identity (2026-12-18)

Worktree /Volumes/tmp/apwt/sl-470 (branch sl/t4-unionident-470 @ tip 7333db03),
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-470. NO commits made (owner handles
git); vendored_stdlib untouched (git status: 6 engine files + 1 new test).

## Hypothesis discrimination (probes BEFORE coding, p_h12/p_te/p_dictfaces/p_slot)
- **H1 CONFIRMED (root cause)**: the TypedDict class's own identity face is
  wrong OUTSIDE unions. vendored typing_extensions._TypedDictMeta.__new__
  mints `type.__new__(meta, 'Protocol', (dict,), ns)` then repairs via
  post-mint `tp_dict.__name__ = name` / `tp_dict.__qualname__ = name`
  (EXACTLY the 'metaclass post-mint __name__ write drop' sl-464 recorded).
  Our engine parked those writes in the CLASS DICT while every identity face
  (slot reads, repr, str, union arm_repr, type(x).__name__) kept answering
  'Protocol'. Standalone probe: Example.__qualname__ = 'Protocol' both
  inside AND outside a union — union logic is innocent.
- **H2 REJECTED**: make_union_pub dedup arms are distinct objects, equality
  sane (A==B False, hash distinct, set keeps 2), no collapse/replace; the
  'Protocol' members ride through unchanged. Same-shape plain-class unions
  were already green — consistent with the issue's alias/BaseModel notes.

## Fix (measured seam = classes.rs/interp.rs name slots; NOT union logic)
CPython type.__setattr__ slot semantics (3.14.7 oracle-verified rows):
- `C.__name__`/`C.__qualname__` writes are SLOTS, not dict entries (dict
  probe stays KeyError); non-str raises "can only assign string to
  DNew.__name__, not 'int'"; the two slots are INDEPENDENTLY live (repr +
  instance-repr follow __qualname__; __name__ reads follow __name__).
- New `NameSlots` on TypeObject + value-side mirror on PyObject
  (name_slot/qualname_slot; Gc/Arc name field is immutable).
- Write site: attr_set_protocol UserClass intercept (both live blocks) ->
  gh470_name_slot_set (payload + mirror + bump_class_versions).
- Read faces routed through eff_name/eff_qualname/class_repr_tail:
  class_attr_get slots (classes.rs 5300/5309), T5 pybind identity arm,
  make_union_pub arm_repr (now full class display face: module from the
  class dict, qualname tail, builtins-stripped), interp repr arms,
  default_instance_repr via class_display_name.
- Side wins (same probes): nested-class repr now dotted
  (`<class '__main__.Outer.Inner'>` — was bare 'Inner'); `X[None]`-style
  sentinel-repr skew (`dict[str, A[None]]`) fixed at the
  park_generic_alias_repr no-args sentinel call site (empty tuple key).
- Adjacent seam (crash witness inside the SAME wall chain,
  vendored typing.py:459 `getattr(owner,'__type_params__',...)` walrus):
  the None-receiver dunder arm inverted from a whack-a-mole DENY-list to
  CPython's exact dir(None) allowlist (26 names) — every other dunder now
  falls to the getattr default (p_none/p_z/p_tp3 byte-match oracle).

## Pins (new file crates/ap-run/tests/union_member_identity_differential.rs)
13/0 live-spawn differential rows: t1 metaclass-rename identity (name/
qualname/module/repr/str/issubclass/dict-absence/instance faces), t2 slot
write semantics (+TypeError text, +instance repr after rename), t3
TypedDict-in-union member identity via the EXACT Protocol-mint mechanism
self-contained (no typing_extensions in harness env — replicated), t4
alias-pollution (rename isolation, dedup, PEP585 reprs), t5 None dunder
surface. RED pre-fix verified (t1/t3/t4/t5 failed on the unfixed tip).

## Gates (all GREEN on the fixed tree, debug helper bins rebuilt per rule)
lib 37/0 | union_fwdref 15/0 | gh456 20/0 | gh459 12/0 | orig_bases 13/0 |
proptype 31/0 | dict_rebind 24/0 | nameerror 20/0 | add_note 22/0 |
fwdref_namespace 14/0 | classes 37/0 | method_surface 42/0 |
union_member_identity 13/0 | ap-cli stdlib_modules 60/0.

## T4 ladder (pure staging, no APX_EXT_DIR, APX_GC_THRESHOLD=100000000)
- Oracle arm: FULL GREEN S1→S5 (`200 {'msg': 'pong', 'n': 1}`, rc 0).
- Ours: rc=1, **2 runs byte-identical** (stderr sha 89ffb6a4…, 17 lines).
- **#470 wall CLOSED**: S1 `import fastapi` (models.py:236 MediaType ->
  dict[str, Example|Reference]) now PASSES both mini (p_mini: schema built
  + validation byte-exact) and full ladder (S1/S2/S3 OK).
- **NEXT-STOP (new, newly-exposed wall — banked, out of #470 scope)**:
  S4 `FastAPI()` -> fastapi/routing.py:2714 APIRouter.__init__ ->
  `super().__init__(...)` -> RuntimeError: **super(): no arguments**.
  Exact 17-line stderr at .scratch/t4gate/logs/ours-ladder.err (sha
  89ffb6a4a27642880ad9d1bfeecfbf2c93a498a583a844b201b1571883811b5f).
  APX_SUPERDBG trace: super_stack depth 8, ALL __plain_fn__ sentinels, the
  APIRouter.__init__ method ctx absent (never staged or popped) on the real
  routing.py frame shape; the transient env-probe chain (KeyError
  'OTEL_PROPAGATORS'/'APX_SFCDBG' "During handling") precedes every
  failure site. Mini replicas (p_super2/3/4/5, p_router2 starlette-Router
  subclass incl. __class__-cell init + Default(...) + conditional **kw)
  ALL PASS both arms — the wall needs the real deep import/init context,
  i.e. a zero-arg-super context-stack leak family bug (gh #464-adjacent
  sentinel discipline), NOT a TypedDict/union issue.
- T4 VERDICT: **NOT GREEN yet** — advanced from "S1 dead at #470 wall" to
  "S1-S3 green, S4 super() wall (next successor issue)". Sole main-merge
  blocker #470 itself is fixed and pinned; the remaining S4 stop needs its
  own filing (suggest: "interp: zero-arg super() context lost deep inside
  APIRouter.__init__ (super_stack sentinel leak, opentelemetry env-probe
  chain witness)").

## Files
- modified: crates/ap-obj/src/classes.rs, crates/ap-obj/src/object.rs,
  crates/ap-run/src/classes.rs, crates/ap-run/src/frame.rs,
  crates/ap-run/src/interp.rs, crates/ap-run/src/methods.rs
- new test: crates/ap-run/tests/union_member_identity_differential.rs
- scratch: .scratch/t4gate/ (staging + logs), .scratch/p_*.py probes,
  .scratch/gates3.log, .scratch/sl-470-verdict.md (this file)
