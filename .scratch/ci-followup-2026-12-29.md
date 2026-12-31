## CI-health sweep follow-up (2026-12-29, both new reds fixed on main)

The 2026-12-29 sweep (.scratch/ci-health-2026-12-29.md) found two new live reds; both fixed and pushed:

1. **Linux link break** (`rust-lld: undefined symbol: apx_word_readable`, first failing run 52547556207, since R105 c084843f5): the R105 census arms call `apx_word_readable` unconditionally at the PyErr_Format seam but the definition lived only in the `__APPLE__` band of apx_shim.c. **Fixed b54e3a43d**: the `!__APPLE__` band now defines it (one word through `apx_linux_range_readable`'s fault-free probe - the gh #182 process_vm_readv/pread machinery). macOS build verified clean; the Linux runner link should go green on the next run.

2. **stdlib-provenance STALE DECLARATION moved to collections.py** (first failing run 52574402449, after the #661/#662/#663 leaf 53ef2b365): the leaf modified vendored collections.py without re-declaring its deviated hash. **Fixed 056ec83e7** (the types.py class, second instance): row re-declared (8a7f8b86), note amended, `stdlib-provenance --check` green (605 files, 165 deviated).

Process note: this is the second manifest-miss after a vendored-file edit (types.py at gh #650 was the first). The landing checklist now needs an explicit step: any commit touching vendored_stdlib/*.py must re-run `cargo xtask stdlib-provenance --check` before push.
