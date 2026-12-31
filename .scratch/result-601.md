## Gate result (2026-12-22, no-build lane on pushed tip 50aee682)

**Verdict: FAIL - gate blocked at WALL-W3 before the byte-diff stage.**
pip 26.2.1 identical on both arms (product arm staged via ANTIPTYHONY_PATH
after W1); target wheel six==1.17.0 (pure-Python, zero deps).

**W2 - engine bug: zero-arg super() inside a property getter raises
`RuntimeError: super(): no arguments`.** Plain-method control case is green
on both arms. (Related but distinct from gh #481, which fixed zero-arg
super() through FastAPI.__init__ - this is the property-getter frame.)
Repro: .scratch/t6pip/ + repro_super0.py.

**W3 - engine bug: dual-base `class Generic[KT, VT]` + `typing.MutableMapping[KT, VT]`
fails with `TypeError: failed to create type (MRO error)` at
vendored_stdlib/abc.py:106.** Blocks urllib3's `_collections.py:27` import,
which blocks pip main from ever running. Repro: repro_mro_generic.py.

**W1 - staging gap (not engine)**: pip module absent from the product
stdlib surface; routed via ANTIPTYHONY_PATH + copied tomllib; pip banner
then byte-identical.

CPython arm reference fully captured: exit 0, 184B stdout, 9-file install
tree with hashes (/Volumes/tmp/t6pip/oracle.*). Fix order W2 -> W3 -> W1,
then re-run the gate for the byte-diff verdict.
