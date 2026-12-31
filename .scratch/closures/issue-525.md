**Face:** `functools.update_wrapper` on a `types.GenericAlias` receiver dies at the wrong attribute - the error names `__wrapped__` where CPython 3.14.7 names `__module__` (oracle first-hand A/B, 2026-12-19).

**Mechanism found (first-hand):** the runtime loads functools from an EMBEDDED vendor face baked into the ap-run binary (WRAPPER_ASSIGNMENTS strings present in the binary image), NOT from `vendored_stdlib/functools.py`. The embedded copy's `update_wrapper` skips every WRAPPER_ASSIGNMENTS setattr (all skipped silently) and reaches the final `wrapper.__wrapped__ = wrapped` line, where our (correct, gh #523-chain) GenericAlias set-reject raises. Byte-identical source exec'd from `functools.__dict__` globals raises at `__module__` exactly like the oracle - proof the running code diverges from the disk `.py`:

```
import functools, typing
ga = typing.GenericAlias(dict, (str,))
functools.update_wrapper(ga, lambda: None)
# ap:  AttributeError: 'types.GenericAlias' object has no attribute '__wrapped__' and no __dict__ ...
# ora: AttributeError: 'types.GenericAlias' object has no attribute '__module__' and no __dict__ ...
```

**Root cause class:** embedded-stdlib copy stale vs `vendored_stdlib/functools.py` (last vendor-side docstring pins the 3.14 tuple; the embedded face behaves like an older revision). Refresh belongs to the stdlib-embed lane (same machinery as the mbc_tables generated-table refresh).

**Context:** landed on main 35be7fac - the GenericAlias attr face (set-reject + __origin__ read delegation) is oracle-exact on direct probes; this issue tracks only the embedded-functools divergence surfaced by that face. Related pre-existing red pin: `attrs_faces_differential::qualname_rewrite_pending_470` (gh #470 qualname-stickiness seam).