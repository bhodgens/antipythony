## Measured baseline (wave-0 recon, 2026-12-22, fresh origin/main @ 1384fb86)

Fresh release binary (sha256 f45ccaeb...), oracle python3.14 3.14.7, runs fenced.
Staging: sys.path.insert of /Users/caimlas/.venv/lib/python3.14/site-packages
(numpy 2.4.3 stock; recipe from the fx-t5r53/r53logs probes, NOT sl-*/.scratch).

**Verdict: RED, byte-identical to the R49 record (2026-12-16) - no regression,
no drift in six days.**
Stop: AttributeError: type object 'numpy.dtype' has no attribute '__ge__' -
the slot-wrapper rich-comparison band. (The README's "docstring row inside
InitOperators" was an earlier ADDLOOP-era round; the fresh measurement supersedes
it.) Pre-stop noise: 20+ add_newdoc pure-python-attach UserWarnings for dtype
class attrs. PEAK_RSS 8.8MB, fence rc=0. CPython arm NUMPY-OK 2.4.3.

Single next wall: land the slot-wrapper rich-comparison face per
NEXT-T5-SCALAR-R50 pricing - foreign-token class Value + R47-registry entry,
BuiltinFn-kind marker numpy.slotwrapper.<name>, respecting the R48B SIGBUS
constraints (doc-attach descriptor-kind crash, set_typeinfo deref, short-block
tp_dict@0x108).

README note: the numpy-chain paragraph ("reaches the ufunc identity-pack band
inside InitOperators") is stale against this measurement - the live stop is
numpy.dtype.__ge__ (R49/R50 band). Update queued for the next README pass.
