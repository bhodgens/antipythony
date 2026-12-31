# STDLEAF-TYPING (gh #663) — lane report (fix/663-typing)

Worktree /Volumes/tmp/apwt/663typing, branch fix/663-typing from origin/main (1d2c04d59).
APPEND-ONLY report; entries appended as work progresses.

## Discovery
- A complete, probe-verified fix for ALL 6 REDs exists as commit 502564399 on branch
  fix/663-typing-faces (28/28 GREEN, byte-exact vs 3.14.7). It was never merged to main.
- Partial faces for t12/t20/t26 landed to main via 7bf09544d (a DIFFERENT variant,
  subsumed by 502564399 with conflicts).

## Baseline on fresh main binary (before this lane's changes)
- t06/t07 GREEN, t08 GREEN, t20 GREEN, t26 GREEN on origin/main already
  (residual faces of 7bf09544d).
- t12 RED: message text already correct ('type object ... Did you mean'),
  divergence = caret band: oracle bands only the attr occurrence
  (`^^^^^^` under `P.__defaults__`); apx bands the whole call. Root:
  502564399's tb_caret.rs `type_object_attr_error_name` extractor was NOT
  carried by 7bf09544d. Ported (tb_caret.rs: call-site or_else + fn).
- Also found on plain classes: oracle suggests '__delattr__' for a plain
  `class P` __defaults__ miss — apx did NOT (main lacks the class-arm
  suggestion at bytecode_interp/ce_objproto emitters). Ported too.

## Ported faces (this lane, on fix/663-typing)
- tb_caret.rs: type_object_attr_error_name extractor + call-site or_else
  (t12 caret band under the attr occurrence).
- ce_objproto.rs attr_miss_text: UserClass arm gains the dir(type)
  did-you-mean suffix (plain-class suggestion face).
- classes.rs class_attr_get tail: same suffix; classes.rs attr_miss_raise:
  same suffix (was already partially present? NO — added this lane).
- classes.rs type_miss_name -> pub(crate); builtins.rs
  MODULE_QUALIFIED_REPR_ONLY -> pub(crate); classes.rs class_attr_get
  __module__ arm consults MODULE_QUALIFIED_REPR_ONLY (t26 face).
- methods.rs lev_lte -> pub(crate).
- Verified: red_baseline 6/6 GREEN (t06 t07 t08 t12 t20 t26).
- Residual (pre-existing, NOT this issue, repro'd on sibling-lane binaries
  from main): `class P: x: int = 1; P.__weakref__` — oracle answers
  `<attribute '__weakref__' of 'P' objects>` (types.MemberDescriptorType),
  apx raises AttributeError. __weakref__/__dict__ descriptor faces on
  user classes.

## Regression triage: facenames_large_a re_regexflag_enum_face
- RED on my tree: `re.I == re.IGNORECASE` answers False (main answers True;
  oracle True). A/B'd:
  - clean main REBUILT IN MY OWN TARGET DIR (crates/ stashed, cargo clean
    ap-run+ap-cli) still answers False => NOT introduced by my diff.
  - the passing binary is the 661coll lane's, which carries an UNCOMMITTED
    re-module edit: build_re drops the re_flag_obj Opaque markers and emits
    the named flags as PLAIN INT constants (ns_const(&ns,"IGNORECASE",i(2)))
    — int==int trivially equal; type(re.I) then answers <class 'int'> vs
    oracle `<flag 'RegexFlag'>`, so that lane trades the repr/type face for
    the == face (its own gh661 pin suite does not cover RegexFlag).
- Verdict: PRE-EXISTING on main (a main-vs-oracle divergence in the re
  flag band: named-flag markers lack an == face), priced as a residual for
  whichever lane owns the re/enum surface (gh #671 family). NOT a gh #663
  regression; no action in this lane.
- Suites re-run on MY binary: gh650 15/0, gh655 20/0, gh668/669 16/0,
  gh203 12/0 — all green. facenames_mid/tiny not affected (0 failures in
  their runs; only large_a re_regexflag red, same pre-existing cause).

## Final verification (12:57 binary, mtime-verified post-rebuild)
- red_baseline probe: 6/6 GREEN (t06 t07 t08 t12 t20 t26), byte-exact
  stdout+stderr+rc vs /opt/homebrew/bin/python3.14, fenced+scrubbed.
  (An earlier 5/6 run hit a STALE BINARY: the mtime check showed the 12:53
  binary predated the final edits — rebuilt, 12:57 binary is 6/6.)
- Pin suite gh663_typing_differential: 15/0 (7 gh663 pins + 8 common
  helpers), cargo debug binary.
- Gates: cargo fmt --all --check CLEAN; gh650_enum 15/0; gh655_dataclasses
  20/0; gh668_gh669 16/0; gh203 12/0. Zero signal exits (all fenced runs
  RC-clean, no 139/138).

## Commit
- 707bb06e5 on fix/663-typing (worktree /Volumes/tmp/apwt/663typing):
  6 files, +295/-8. NOT pushed, NOT merged to main.
- Key context for the orchestrator: branch fix/663-typing-faces holds the
  SUPerseding full fix 502564399 (28/28, +620/-27 across 8 files incl.
  large interp.rs/builtins.rs arms) — merging EITHER 707bb06e5 (minimal,
  verified on current main) OR 502564399 (complete, rebases with conflicts
  into 7bf09544d's landed variants) closes gh #663; this lane recommends
  502564399 for the fuller cause-site coverage once an owner resolves the
  variant conflict.
