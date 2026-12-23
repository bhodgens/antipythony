"""gh #613 differential pin — REFERENCE ARM (/opt/homebrew/bin/python3.14).

Same body as probe_gh613_product_arm.py; verdict lines must byte-match.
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
    results.append(("E_subclass", "TypeError", str(e)))
except TypeError as e:
    results.append(("E_subclass", "TypeError", str(e)))

for name, a, b in results:
    line = f"VERDICT {name}: {a}" + (f" | {b}" if b is not None else "")
    print(line)
