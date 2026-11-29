"""Pure-py pydantic_core shim (probe-only staging, per NEXT-T3-S2.5 spec).

Real types: SchemaValidator/SchemaSerializer/ValidationError/PydanticUndefined
+ __version__ passing the version gate; core_schema members are real CLASSES
(pydantic builds runtime type-unions over them in _core_utils.py); Handler
members are typing.Protocol subclasses (pydantic subclasses them as
`class X(core_schema.Y, Protocol)`).
"""
from . import core_schema
from ._pydantic_core import (
    SchemaValidator,
    SchemaSerializer,
    ValidationError,
    PydanticUndefined,
    PydanticUndefinedType,
    PydanticSerializationUnexpectedValue,
    CoreConfig,
    MISSING,
    Some,
    PydanticCustomError,
    PydanticKnownError,
    PydanticOmit,
    to_jsonable_python,
    Url,
    MultiHostUrl,
    CoreSchema,
)

__version__ = "2.50.1"

__all__ = [
    "__version__",
    "core_schema",
    "SchemaValidator",
    "SchemaSerializer",
    "ValidationError",
    "PydanticUndefined",
    "PydanticSerializationUnexpectedValue",
]
