"""pydantic_core.core_schema shim (probe-only staging, NEXT-T3-S2.5 spec).

Schema fns are inert markers; TYPE names are real classes; Handler/typing
members are real typing.Protocol subclasses (pydantic subclasses them).
Generated from CPython 3.14 pydantic_core.core_schema dir().
"""

import sys
from typing import Protocol, Any, Callable, Literal, TypeVar, Mapping, Hashable, Pattern

class _SchemaMarker:
    def __init__(self, *args, **kwargs):
        self.__dict__.update(kwargs)
    def __repr__(self):
        return type(self).__name__ + "(...)"
    def get(self, key, default=None):
        return self.__dict__.get(key, default)
    def pop(self, key, *default):
        return self.__dict__.pop(key, *default)
    def keys(self):
        return self.__dict__.keys()
    def items(self):
        return self.__dict__.items()
    def __contains__(self, key):
        return key in self.__dict__
    def __getitem__(self, key):
        return self.__dict__[key]

for _name in ('any_schema', 'arguments_parameter', 'arguments_schema', 'arguments_v3_parameter', 'arguments_v3_schema', 'bool_schema', 'bytes_schema', 'call_schema', 'callable_schema', 'chain_schema', 'complex_schema', 'computed_field', 'custom_error_schema', 'dataclass_args_schema', 'dataclass_field', 'dataclass_schema', 'date', 'date_schema', 'datetime', 'datetime_schema', 'decimal_schema', 'definition_reference_schema', 'definitions_schema', 'deprecated', 'dict_schema', 'enum_schema', 'field_after_validator_function', 'field_before_validator_function', 'field_plain_validator_function', 'field_wrap_validator_function', 'filter_dict_schema', 'filter_seq_schema', 'float_schema', 'format_ser_schema', 'frozenset_schema', 'general_after_validator_function', 'general_before_validator_function', 'general_plain_validator_function', 'general_wrap_validator_function', 'generator_schema', 'int_schema', 'invalid_schema', 'is_instance_schema', 'is_subclass_schema', 'json_or_python_schema', 'json_schema', 'lax_or_strict_schema', 'list_schema', 'literal_schema', 'missing_sentinel_schema', 'model_field', 'model_fields_schema', 'model_schema', 'model_ser_schema', 'multi_host_url_schema', 'no_info_after_validator_function', 'no_info_before_validator_function', 'no_info_plain_validator_function', 'no_info_wrap_validator_function', 'none_schema', 'nullable_schema', 'plain_serializer_function_ser_schema', 'set_schema', 'simple_ser_schema', 'str_schema', 'tagged_union_schema', 'time', 'time_schema', 'timedelta', 'timedelta_schema', 'to_string_ser_schema', 'tuple_positional_schema', 'tuple_schema', 'tuple_variable_schema', 'typed_dict_field', 'typed_dict_schema', 'union_schema', 'url_schema', 'uuid_schema', 'with_default_schema', 'with_info_after_validator_function', 'with_info_before_validator_function', 'with_info_plain_validator_function', 'with_info_wrap_validator_function', 'wrap_serializer_function_ser_schema'):
    def _mk(n=_name):
        def _fn(*args, **kwargs):
            d = dict(kwargs)
            d.setdefault('type', n[:-7] if n.endswith('_schema') else n)
            return d
        _fn.__name__ = n
        return _fn
    globals()[_name] = _mk()

class _HandlerProto(Protocol):
    def __call__(self, *args, **kwargs): ...

for _n in ('AfterValidatorFunctionSchema', 'Any', 'AnySchema', 'ArgumentsParameter', 'ArgumentsSchema', 'ArgumentsV3Parameter', 'ArgumentsV3Schema', 'BeforeValidatorFunctionSchema', 'BoolSchema', 'BytesSchema', 'CallSchema', 'Callable', 'CallableSchema', 'ChainSchema', 'ComplexSchema', 'ComputedField', 'ContextT', 'CoreConfig', 'CoreSchema', 'CoreSchemaFieldType', 'CoreSchemaType', 'CustomErrorSchema', 'DataclassArgsSchema', 'DataclassField', 'DataclassSchema', 'DateSchema', 'DatetimeSchema', 'Decimal', 'DecimalSchema', 'DefinitionReferenceSchema', 'DefinitionsSchema', 'DictSchema', 'EnumSchema', 'ErrorType', 'ExpectedSerializationTypes', 'ExtraBehavior', 'FieldPlainInfoSerializerFunction', 'FieldPlainNoInfoSerializerFunction', 'FieldSerializationInfo', 'FieldWrapInfoSerializerFunction', 'FieldWrapNoInfoSerializerFunction', 'FloatSchema', 'FormatSerSchema', 'FrozenSetSchema', 'GeneralPlainInfoSerializerFunction', 'GeneralPlainNoInfoSerializerFunction', 'GeneralWrapInfoSerializerFunction', 'GeneralWrapNoInfoSerializerFunction', 'GeneratorSchema', 'Hashable', 'IncExCall', 'IncExDict', 'IncExDictOrElseSerSchema', 'IncExDictSerSchema', 'IncExSeqOrElseSerSchema', 'IncExSeqSerSchema', 'IntSchema', 'InvalidSchema', 'IsInstanceSchema', 'IsSubclassSchema', 'JsonOrPythonSchema', 'JsonSchema', 'JsonType', 'LaxOrStrictSchema', 'ListSchema', 'Literal', 'LiteralSchema', 'MYPY', 'Mapping', 'MissingSentinelSchema', 'ModelField', 'ModelFieldsSchema', 'ModelSchema', 'ModelSerSchema', 'MultiHostUrlSchema', 'NoInfoValidatorFunction', 'NoInfoValidatorFunctionSchema', 'NoInfoWrapValidatorFunction', 'NoInfoWrapValidatorFunctionSchema', 'NoneSchema', 'NullableSchema', 'Pattern', 'PlainSerializerFunctionSerSchema', 'PlainValidatorFunctionSchema', 'Protocol', 'PydanticUndefined', 'Required', 'SerSchema', 'SerializationInfo', 'SerializerFunction', 'SerializerFunctionWrapHandler', 'SetSchema', 'SimpleSerSchema', 'StringSchema', 'TYPE_CHECKING', 'TaggedUnionSchema', 'TimeSchema', 'TimedeltaSchema', 'ToStringSerSchema', 'TupleSchema', 'TypeAlias', 'TypeVar', 'TypedDict', 'TypedDictField', 'TypedDictSchema', 'Union', 'UnionSchema', 'UrlSchema', 'UuidSchema', 'ValidationFunction', 'ValidationInfo', 'ValidatorFunctionWrapHandler', 'VarKwargsMode', 'WhenUsed', 'WithDefaultSchema', 'WithInfoValidatorFunction', 'WithInfoValidatorFunctionSchema', 'WithInfoWrapValidatorFunction', 'WithInfoWrapValidatorFunctionSchema', 'WrapSerializerFunction', 'WrapSerializerFunctionSerSchema', 'WrapValidatorFunction', 'WrapValidatorFunctionSchema'):
    globals()[_n] = type(
        _n,
        (object,),
        {
            "__module__": __name__,
            "__init__": lambda self, *a, **k: self.__dict__.update(k),
            "get": lambda self, key, default=None: self.__dict__.get(key, default),
            "__contains__": lambda self, key: key in self.__dict__,
            "__getitem__": lambda self, key: self.__dict__[key],
            "__class_getitem__": classmethod(lambda cls, item: cls),
        },
    )

sys.modules[__name__].__dict__.update({'Any': Any, 'Callable': Callable, 'Literal': Literal, 'TypeVar': TypeVar, 'Mapping': Mapping, 'Hashable': Hashable, 'Pattern': Pattern, 'JsonType': Any, 'IncExCall': Any, 'IncExDict': Any, 'IncExSeq': Any, 'TypeAlias': Any, 'MYPY': False, 'TYPE_CHECKING': False})


for _n in ('AfterValidatorFunction', 'BeforeValidatorFunction', 'GeneralPlainValidatorFunction', 'GeneralWrapValidatorFunction', 'NoInfoValidatorFunction', 'NoInfoWrapValidatorFunction', 'WithInfoValidatorFunction', 'WithInfoWrapValidatorFunction', 'FieldPlainInfoSerializerFunction', 'FieldPlainNoInfoSerializerFunction', 'FieldWrapInfoSerializerFunction', 'FieldWrapNoInfoSerializerFunction', 'GeneralPlainInfoSerializerFunction', 'GeneralPlainNoInfoSerializerFunction', 'GeneralWrapInfoSerializerFunction', 'GeneralWrapNoInfoSerializerFunction', 'SerializerFunctionWrapHandler', 'WrapSerializerFunction', 'WrapValidatorFunction', 'ValidationFunction', 'ComputedField', 'ValidatorFunctionWrapHandler', 'WrapValidatorFunctionSerSchema', 'ValidatorFunction', 'SerializerFunction'):
    globals()[_n] = type(_n, (_HandlerProto,), {"__module__": __name__, "_is_protocol": True})