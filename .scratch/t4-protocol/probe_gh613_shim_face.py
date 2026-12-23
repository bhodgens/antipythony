"""gh #613 shim-face arm (PRODUCT ONLY, run by the fence harness).

Resolve pydantic_core through the CE shim (APX_EXT_DIR must point at
t3chat/deps; ANTIPTYHONY_PATH must NOT carry deps_pure) and subclass
core_schema.ValidatorFunctionWrapHandler under Protocol -- the fv:527 shape.

RED pre-fix (shim mints a PLAIN FromSpec type -> _ProtocolMeta raises
"Protocols can only inherit from other protocols"); GREEN post-fix (shim
mints through typing.Protocol -> subclass OK). Requires the fence harness and
a libpydantic_core.so rebuilt from the patched pydantic_core.c (orchestrator
build step). CPython reference never loads this shim; the equivalent face is
documented as arm A of the ref/product arm probes.
"""
import sys

assert sys.version_info[:2] == (3, 14), sys.version
import typing
from typing import Protocol, TypeVar

_ModelTypeCo = TypeVar("_ModelTypeCo", covariant=True)
import pydantic_core as pc  # top-level import takes the APX_EXT_DIR dlopen seam
cs = pc.core_schema

V = cs.ValidatorFunctionWrapHandler
print("F_module " + ("shim" if getattr(pc, "__file__", None) is None else "file:" + str(pc.__file__)))
print("F_face mro=" + ",".join(getattr(b, "__name__", str(b)) for b in V.__mro__))
print("F_face is_protocol=" + str(getattr(V, "_is_protocol", "MISSING")))
try:
    class ModelWrapValidatorHandler(V, Protocol[_ModelTypeCo]):  # type: ignore[misc]
        pass
    print("VERDICT F_subclass: OK")
except TypeError as e:
    print("VERDICT F_subclass: TypeError |", e)
