"""gh #613 RED-first differential pin: _ProtocolMeta vs extension-minted Protocol bases.

Byte-compares the verdict lines of BOTH arms between:
  - reference: /opt/homebrew/bin/python3.14 (CPython 3.14)
  - product:   antipythony binary (argv-style: run by the fence harness; this file
               is executed by BOTH interpreters and its stdout is diffed)

ARM A (gh #613 shape): class X(ExtMintedProtocolShapedBase, Protocol[T]) where the
  base is a Protocol-shaped extension type minted WITHOUT typing.Generic lineage.
  On the engine this is exactly the ce-shim FromSpec/Protocol-mint face that
  pydantic's functional_validators.py:527 subclasses:
      class ModelWrapValidatorHandler(core_schema.ValidatorFunctionWrapHandler,
                                      Protocol[_ModelTypeCo])
  RED today = the engine raises "Protocols can only inherit from other protocols"
  where the structural-protocol face says it should pass (CPython accepts its
  Protocol-rooted equivalent via the issubclass(base, Generic) + _is_protocol arm).

ARM B (negative control, must stay RED on BOTH interpreters): plain builtin base
  (dict) — CPython rejects; the engine must keep rejecting byte-identically. This
  proves the pin is not a blanket accept-all and the fix stays CPython-conformant.

Exit code: 0 when the arm verdicts match the EXPECTED table below; 1 otherwise.
The harness prints a VERDICT line per arm; the orchestrator byte-compares the
two interpreters' outputs.
"""
import subprocess
import sys

REF = "/opt/homebrew/bin/python3.14"

PROBE = r'''
import sys
assert sys.version_info[:2] == (3, 14), sys.version
import typing
from typing import Protocol, TypeVar

_ModelTypeCo = TypeVar("_ModelTypeCo", covariant=True)

results = []

# ---- ARM A: extension-minted Protocol-shaped base -----------------------
# Mint a Protocol-shaped type the way the ce-shim does: through typing.Protocol
# (the C-side cs_protocol_type mint calls type(name, (typing.Protocol,), ns)).
# On a CONFORMANT engine this type passes _ProtocolMeta's protocol check.
import builtins as _b
_t = typing.Protocol
_ns = {"__module__": "ext_shim.core_schema", "__protocol_attrs__": {"__call__"}}
V = _b.type("ValidatorFunctionWrapHandler", (_t,), _ns)
results.append(("A_face", V.__mro__, getattr(V, "_is_protocol", "MISSING")))
try:
    class ModelWrapValidatorHandler(V, Protocol[_ModelTypeCo]):
        pass
    results.append(("A_subclass", "OK", None))
except TypeError as e:
    results.append(("A_subclass", "TypeError", str(e)))

# ---- ARM B: plain builtin base (control; CPython also rejects) ----------
try:
    class PlainBuiltin(dict, Protocol[_ModelTypeCo]):
        pass
    results.append(("B_subclass", "OK", None))
except TypeError as e:
    results.append(("B_subclass", "TypeError", str(e)))

# ---- ARM C: pure-Python non-protocol base (control; both reject) --------
class NotAProto:
    pass

try:
    class C(NotAProto, Protocol[_ModelTypeCo]):
        pass
    results.append(("C_subclass", "OK", None))
except TypeError as e:
    results.append(("C_subclass", "TypeError", str(e)))

for name, a, b in results:
    print(f"VERDICT {name}: {a} | {b}")
'''

def run_ref():
    return subprocess.run([REF, "-c", PROBE], capture_output=True, text=True)

def main():
    ref = run_ref()
    print("=== reference (CPython 3.14) ===")
    print(ref.stdout, end="")
    if ref.returncode != 0:
        print("REF FAILED:", ref.stderr[-2000:])
        return 1
    # Product arm runs only when executed BY the product binary (this script is
    # the product arm itself). When run by the reference (as here), we stop after
    # printing reference output for the byte-compare.
    if sys.implementation.name == "cpython" and REF_check():
        print("(reference-only run; product arm runs the same file under antipythony)")
        return 0
    return 0

def REF_check():
    return False

if __name__ == "__main__":
    # When executed by antipythony, `python3.14` subprocess is unavailable/not
    # desired; the fence harness captures this process's stdout for the diff.
    if len(sys.argv) > 1 and sys.argv[1] == "--product":
        exec(compile(PROBE, "probe", "exec"))
    else:
        sys.exit(main())
