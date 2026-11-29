"""pydantic_core._pydantic_core native-surface shim (probe-only staging).

The native names pydantic 2.14 touches on the `pydantic_core._pydantic_core`
module; shimmed honestly (inert markers — shim schemas carry no
definition-ref members, so _schema_gather never fires).
"""


class SchemaValidator:  # noqa: D101 — probe shim (store-kwargs posture)
    def __init__(self, schema, definitions=None, **kwargs):
        self.schema = schema

    def validate_python(self, value, **kwargs):
        self_instance = kwargs.get("self_instance")
        if self_instance is not None and isinstance(value, dict):
            # CPython pydantic_core sets __pydantic_fields_set__ FIRST (the
            # model's own __setattr__ handler reads it on every field set).
            setattr(self_instance, "__pydantic_fields_set__", set(value.keys()))
            setattr(self_instance, "__pydantic_extra__", None)
            setattr(self_instance, "__pydantic_private__", None)
            for k, v in value.items():
                setattr(self_instance, k, v)
            return self_instance
        return value

    validate_json = validate_python
    validate_strings = validate_python
    validate_assignment = validate_python

    def isinstance_python(self, value, **kwargs):
        return True

    isinstance_json = isinstance_python

    def iter_errors(self, value, **kwargs):
        return iter([])


class SchemaSerializer:  # noqa: D101
    def __init__(self, schema, core_config=None, **kwargs):
        self.schema = schema

    def to_python(self, value, **kwargs):
        return dict(vars(value)) if hasattr(value, "__dict__") else value

    to_json = to_python

    def to_python_with_info(self, value, **kwargs):
        return self.to_python(value, **kwargs)


class ValidationError(ValueError):
    @classmethod
    def from_exception_data(cls, title, exc):
        return cls(str(exc))


class PydanticUndefinedType:
    _instance = None

    def __new__(cls):
        if cls._instance is None:
            cls._instance = super().__new__(cls)
        return cls._instance

    def __repr__(self):
        return "PydanticUndefined"

    def __bool__(self):
        return False


PydanticUndefined = PydanticUndefinedType()


CoreSchema = dict


class CoreConfig:
    def __init__(self, **kwargs):
        self.__dict__.update(kwargs)

    def get(self, key, default=None):
        return self.__dict__.get(key, default)

    def __contains__(self, key):
        return key in self.__dict__

    def __getitem__(self, key):
        return self.__dict__[key]


class _Missing:
    _instance = None

    def __new__(cls):
        if cls._instance is None:
            cls._instance = super().__new__(cls)
        return cls._instance

    def __repr__(self):
        return "MISSING"

    def __bool__(self):
        return False


MISSING = _Missing()


class Some:
    def __init__(self, value):
        self.value = value

    def __repr__(self):
        return f"Some({self.value!r})"


class PydanticCustomError(ValueError):
    def __init__(self, error_type, message, context=None):
        super().__init__(message)
        self.type = error_type
        self.context = context or {}


class PydanticKnownError(ValueError):
    def __init__(self, error_type, context=None):
        super().__init__(error_type)
        self.type = error_type
        self.context = context or {}


class PydanticOmit(Exception):
    pass


def to_jsonable_python(obj, **kwargs):
    return obj


class Url(str):
    def __new__(cls, s):
        return super().__new__(cls, s)


MultiHostUrl = Url


class PydanticSerializationUnexpectedValue(Exception):
    pass


class _SchemaGather:
    MissingDefinitionError = type(
        "MissingDefinitionError", (Exception,), {"__module__": __name__}
    )

    def gather_schemas_for_cleaning(self, *args, **kwargs):  # pragma: no cover
        return ({}, [])


_schema_gather = _SchemaGather()


def gather_schemas_for_cleaning(*args, **kwargs):  # pragma: no cover
    return _gather_result()


def _gather_result():
    # GatherResult TypedDict shape (shim schemas carry no definition-ref
    # members, so collected_references is empty).
    return {
        "collected_references": {},
        "deferred_discriminator_schemas": [],
    }
