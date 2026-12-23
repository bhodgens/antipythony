"""gh #613 differential pin — PRODUCT ARM (run by the fence harness).

Byte-compares the VERDICT lines against probe_gh613_ref_arm.py run under
/opt/homebrew/bin/python3.14. All four arms must produce IDENTICAL verdict
lines on both interpreters (byte-exact differential conformance).

Arms:
  A  Protocol-lineage base (type(name,(typing.Protocol,),ns)) + Protocol[T]
     subclass — the fv:527 shape via the shim's cs_protocol_type mint.
     Both interpreters: OK.
  B  plain builtin base (dict) — both interpreters: TypeError
     ("Protocols can only inherit from other protocols, got <class 'dict'>").
     Control: proves the pin is not a blanket accept-all.
  C  pure-Python non-protocol base — both interpreters: TypeError.
  D  Protocol-lineage base WITHOUT __protocol_attrs__ in ns (mint carries the
     face via Protocol in MRO only) — both interpreters: OK.
  E  plain FromSpec-face base (object-rooted, no Protocol face at all) —
     both interpreters: TypeError. This is the pre-gh#613-fix shim face that
     used to reach _ProtocolMeta; after the shim fix it is no longer minted,
     but the pin keeps the rejection face locked (CPython rejects it too).
"""
import sys

assert sys.version_info[:2] == (3, 14), sys.version
import typing
from typing import Protocol, TypeVar

_ModelTypeCo = TypeVar("_ModelTypeCo", covariant=True)

results = []
import builtins as _b

# ---- ARM A: Protocol-lineage mint (fv:527 shape) -------------------------
_ns = {"__module__": "pydantic_core.core_schema", "__protocol_attrs__": {"__call__"}}
V = _b.type("ValidatorFunctionWrapHandler", (typing.Protocol,), _ns)
results.append(("A_face",
                "mro=" + ",".join(getattr(b, "__name__", str(b)) for b in V.__mro__),
                "is_protocol=" + str(getattr(V, "_is_protocol", "MISSING"))))
try:
    class ModelWrapValidatorHandler(V, Protocol[_ModelTypeCo]):  # type: ignore[misc]
        pass
    results.append(("A_subclass", "OK", None))
except TypeError as e:
    results.append(("A_subclass", "TypeError", str(e)))

# ---- ARM B: plain builtin base (control) ---------------------------------
try:
    class PlainBuiltin(dict, Protocol[_ModelTypeCo]):  # type: ignore[misc]
        pass
    results.append(("B_subclass", "OK", None))
except TypeError as e:
    results.append(("B_subclass", "TypeError", str(e)))

# ---- ARM C: pure-Python non-protocol base (control) ----------------------
class NotAProto:
    pass

try:
    class C(NotAProto, Protocol[_ModelTypeCo]):  # type: ignore[misc]
        pass
    results.append(("C_subclass", "OK", None))
except TypeError as e:
    results.append(("C_subclass", "TypeError", str(e)))

# ---- ARM D: Protocol-lineage mint, face via MRO only ---------------------
_ns2 = {"__module__": "pydantic_core.core_schema"}
V2 = _b.type("WhenUsedHandler", (typing.Protocol,), _ns2)
try:
    class D(V2, Protocol[_ModelTypeCo]):  # type: ignore[misc]
        pass
    results.append(("D_subclass", "OK", None))
except TypeError as e:
    results.append(("D_subclass", "TypeError", str(e)))

# ---- ARM E: plain object-rooted ext face (no Protocol markers) -----------
V3 = _b.type("PlainSchemaType", (object,), {"__module__": "pydantic_core.core_schema"})
try:
    class E(V3, Protocol[_ModelTypeCo]):  # type: ignore[misc]
        pass
    results.append(("E_subclass", "OK", None))
except TypeError as e:
    results.append(("E_subclass", "TypeError", str(e)))
# NOTE: E_subclass MUST be TypeError on both interpreters (plain ext face is
# rejected by CPython too; arm E locks that rejection, it is not a bug).

for name, a, b in results:
    line = f"VERDICT {name}: {a}" + (f" | {b}" if b is not None else "")
    print(line)
