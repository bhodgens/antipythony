# NEXT-T5-SCALAR-R18 — foreign_type_name HARDENED (fault-free vm_read) + THE +0x8 WALK_META
# FLIP RE-LANDED behind it. GATE MET: the R16/R17 "ArrayMethod ... is not a DType" identity
# TypeError stop is GONE (3/3 rc=0); the import advances past the whole legacy ArrayMethod
# registration band. New classified stop: the AddCastingImplementation __common dedupe
# RuntimeError. Suites all >= baseline (numpy189 11/0 — one ABOVE the recorded 10).

Date: 2026-12-07. Branch fix-t5-r18 @ 9dc3f69f (worktree ~/.git/worktrees/fix-t5-r18,
.cargo/config.toml pinned to target-r18, off the fix-189 tip 32a9e447 incl. R17-WIP-NOTES.md;
the R17 stash faces re-landed from fix-t5-r17 stash@{0}).

## FACE 1 — foreign_type_name FAULT-FREE (exports_pyfunc.rs + apx_shim.c)

The raw byte walk after only a >=0x1000 range gate SEGVs on the R17 plausible-but-unmapped
tp_name word (0x73fa06e90 — passes the gate, faults on deref). Now:
- apx_cstr_plausible(tp_name) gates the whole walk (1 = readable printable NUL-terminated).
- NEW SHIM FACE apx_read_byte(addr, &ok, &out): per-byte vm_read_overwrite (fault-free),
  pointer out-params (plain Rust-extern ABI shape — no struct return). Non-Apple stub
  answers ok=0 (the callers' contract keeps Linux correct, gh #89 posture).
- Unreadable/unmapped words take the EXISTING None contract. Readable strings byte-exact.

## FACE 2 — THE +0x8 FLIP (state.rs numpy_walk_shells)

walk_meta+0x8 = base+0x302468 (&PyArrayDTypeMeta_Type static) — the R17 A/B (b) face,
re-landed now that the repr-side SEGV it exposed is defeated. The R17 IsSubtype shell arm
(exports_pydantic.rs) + the post-init tp_base refresh (+0x100) landed with it (inert until
this flip; now the base chain is consistent).

## THE NEW CLASSIFIED STOP (the next leaf's target)

`RuntimeError: A cast was already added for <walk_meta token> -> BoolDType.
(method: <class '<???>'>)` — exec slot -1, rc=0 CLEAN 3/3.

GROUND TRUTH (objdump _multiarray_umath.cpython-314-darwin.so):
- PyErr_Format message "A cast was already added for %S -> %S. (method: %s)" at 0x2a36c1.
- PyArray_AddCastingImplementation (e8cb0): e8cf8 calls PyDict_Contains(cache,
  [dtypes[0]+0x3c8]+0x68) (stub 2870e8 = _PyDict_Contains); w0==0 (MISS) branches to the
  RAISE at e8d8c; the %S #1 arg is [dtypes[0]+0x3c8]+0x68 — the impl-identity object numpy
  caches at casting_impl+0x68; the store path (e8df8..e8e20) writes dtypes[1] to
  impl+0x60 under the refcnt-immortal check (0x50000c0000000 >> 56 != 0).
- The cache IS our anchored __common dict (0x...c9c8 — trace confirms the dict block).
- The dedupe KEY ([impl+0x68]) resolves through to_value to our walk_meta token on the
  failing call, but the SECOND registration's key never answers the same Value — numpy
  stores one impl-identity object per cast pair and our identity economy re-mints per
  crossing. IDENTITY face, gh #95 lineage (mint-time token enrichment FORBIDDEN).

EN-ROUTE FACES (landed, inert for the stop): an identity-cached token for the walk_meta
shell in block_class_values (answered BEFORE to_value's UNMINTED arm) + a from_value
reverse arm (token -> the shell block, mirroring heaptype_block_for_class_value) + a
descr-key face (ob_type == walk_meta -> cached token keyed by descr address). A bare
note_minted flag was TRIED FIRST and REVERTED (the zeroed shell payload took the borrow
arms — the '<. object at ...>' garbage repr).

## GATE (env -u CARGO_TARGET_DIR, target-r18; mtime-verified)

- Probe (/tmp/t5r16_probe.py, release): rc=0 3/3 — ADVANCE (the identity TypeError stop
  is GONE; new classified stop above).
- Suites: strdtype 11/0, addtype 10/0, numpyexec 11/0, numpy189 11/0 (baseline 10 —
  ABOVE), detach 10/0, values 53/53 (ap-conform corpus, all rc=0).
- exports_containers.rs tuple regions untouched.
- t5_release_chain_smoke FAILED (rc=139 SEGV in the torch chain) — PRE-EXISTING on the
  parent: A/B-verified on fix-189 tip 32a9e447 (own CARGO_TARGET_DIR target-r18ab),
  IDENTICAL stop (last trace line torch._C
  _functionalize_are_all_mutations_under_no_grad_or_inference_mode, no METACLASS mint on
  EITHER binary). Not R18 damage — the gh #96 latent ce-bridge UB family or an
  environment drift since the pin last passed; needs its own leaf.

## NEXT (R19)

The AddCastingImplementation __common dedupe identity: make [impl+0x68] (and the
Contains probe) resolve to a STABLE identity Value across registrations of the same cast
pair — likely a casting_impl-identity registry keyed by the (from,to) descr pair, or
extending the identity-cache face to whatever object occupies impl+0x68 at mint time.
Read AddCastingImplementation's full body + who allocates the impl record
(PyArrayMethod_FromSpec_int return path) BEFORE implementing — the R17 lesson (re-verify
the priced wall's premise with the trace first).

## FILES

- crates/ap-ce/src/exports_pyfunc.rs (foreign_type_name fault-free)
- crates/ap-ce/c/apx_shim.c (apx_read_byte, both __APPLE__ arms)
- crates/ap-ce/src/state.rs (+0x8 flip re-landed; shell identity-cache)
- crates/ap-ce/src/exports_pydantic.rs (R17 IsSubtype shell arm, re-landed)
- crates/ap-ce/src/value_conv.rs (identity-cache faces in to_value)
- crates/ap-ce/src/state.rs from_value (the shell reverse arm)
- .cargo/config.toml (target-r18)
