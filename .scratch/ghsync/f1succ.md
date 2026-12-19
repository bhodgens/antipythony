Follow-up from the gh #441 landing (leaf sl-tb residuals F1/F2; verdict .hermes/audits/2026-12-17-stretch-ladder/ 441-sl-tb-verdict.md @ branch stretch-ladder-202612).

After the frame-lifecycle fixes (849ce00b), TREE-tier tracebacks are oracle byte-exact including chained sections. Two residuals stay open:
- F1: the BYTECODE tier's frame-exit never appends to exc.tb, so cause/context links on promoted (warm) functions still render short. Fix seam: exc.tb propagation in call_body_bytecode (bytecode_interp.rs mirrors landed for the four lifecycle fixes; propagation is the missing fifth).
- F2: vendored_stdlib/traceback.py module renderer (print_exc of a freshly-caused link) shows a header where CPython omits it - needs a vendored-owned leaf (frozen-tag discipline + provenance gate).

Disclosed in the #441 close; #441 itself closes at main-merge. This successor keeps the residue dispatched.

Revisit condition: any warm-tier traceback parity work or T2 gate re-run.