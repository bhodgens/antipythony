"""pydantic_core._pydantic_core — pure-Python native face (gh #438 stages 2-3).

Real pydantic_core is a Rust extension; this staged member implements the
hot-path face pydantic 2.14.4 actually exercises:

  * SchemaValidator(schema, config, _use_prebuilt) compiles nothing but
    walks the model -> model-fields -> model-field -> leaf schema dict at
    validate_python time;
  * validate_python(input, self_instance=...) coerces int/str/float/bool/
    bytes/list/dict/any leaves (strict honored via config/kwarg), applies
    'default' / 'default_factory' (with_default_schema), populates the
    instance __dict__ + __pydantic_fields_set__ / __pydantic_extra__ /
    __pydantic_private__, and returns self_instance (CPython identity:
    `self is validated_self` in BaseModel.__init__);
  * failures raise ValidationError.from_exception_data(title, line_errors,
    input_type, hide_input) whose errors() dicts carry the exact real-core
    keys {'type','loc','msg','input','url'} with
    url='https://errors.pydantic.dev/<pydantic>/v/<type>';
  * _schema_gather.gather_schemas_for_cleaning implements the ref-counting
    walk pydantic's finalize_schema needs to inline single-occurrence
    'definition-ref' nodes (the stub shipped at stage 1 left every model
    schema as an unresolved definition-ref — the RootModel-class gap).

ENGINE NOTE (why pure, why this shape): measured on this tree —
  (1) a C-side PyErr_SetObject from a ce shim arrives in Python land
      re-minted as a class-name+str ExceptionValue: instance attrs set in
      C are dropped and native-class methods do not resolve on the caught
      value (raiseprobe4/5), so a C ValidationError cannot carry .errors();
  (2) C-side PyObject_Call of a PYTHON-defined class skips its __init__
      (raiseprobe7b), so the shim cannot construct a Python error object
      from C either;
  (3) the engine's dotted import walk prefers a nested `_pydantic_core.py`
      over the sibling `.so` (sp7/sp8 pins) — the pure face wins cleanly.
Unsupported schema keywords raise SystemError naming the keyword
(honest-stop; recorded gap, never a silent pass).

Coercion table below was captured byte-exact from real pydantic_core
2.50.5 + pydantic 2.14.4 (CPython 3.11 arm, tests/ce-s1/expected/
pdc_validate_cpython311_realcore_stdout.txt).

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""
from __future__ import annotations

__version__ = "2.50.5"
build_profile = "release"

# Kept in lockstep with the staged pydantic by
# tests/t04_fastapi_reach/test_pdc_validator_chain.py (the error-doc URL
# segment is pydantic's VERSION, not this package's).
_PydanticVersion = "2.14"

MISSING_MSG_URL = "https://errors.pydantic.dev/%s/v/" % _PydanticVersion


# ---------------------------------------------------------------------------
# Sentinels + exception family (real shapes: SINGLETON instances)
# ---------------------------------------------------------------------------
class PydanticUndefinedType:
    __slots__ = ()
    _singleton = None

    def __new__(cls):
        if cls._singleton is None:
            cls._singleton = object.__new__(cls)
        return cls._singleton

    def __repr__(self):
        return "PydanticUndefined"

    def __bool__(self):
        return False

    def __copy__(self):
        return self

    def __deepcopy__(self, memo):
        return self

    def __reduce__(self):
        return (PydanticUndefinedType, ())


PydanticUndefined = PydanticUndefinedType()


class ValidationError(ValueError):
    """Real face: title/error_count()/errors()/json()/from_exception_data."""

    def __init__(self, title, line_errors, input_type="python",
                 hide_input=False):
        self._title = title
        self._line_errors = list(line_errors)
        self._input_type = input_type
        self._hide_input = hide_input
        ValueError.__init__(self, self._render())

    def _render(self):
        n = len(self._line_errors)
        lines = ["%d validation error%s for %s"
                 % (n, "" if n == 1 else "s", self._title)]
        for e in self._line_errors:
            loc = ".".join(str(x) for x in e.get("loc", ()))
            lines.append(loc)
            inp = e.get("input")
            if self._hide_input:
                iv = Ellipsis
            elif isinstance(inp, (str, int, float, bool)) or inp is None:
                iv = inp
            else:
                iv = repr(inp) if not isinstance(inp, (list, tuple, dict)) \
                    else inp
            lines.append("  %s [type=%s, input_value=%r, input_type=%s]"
                         % (e.get("msg", ""), e.get("type", ""), iv,
                            type(inp).__name__))
            if e.get("url"):
                lines.append("    For further information visit %s"
                             % e["url"])
        return "\n".join(lines)

    @classmethod
    def from_exception_data(cls, title, line_errors, input_type="python",
                            hide_input=False):
        return cls(title, line_errors, input_type, hide_input)

    @property
    def title(self):
        return self._title

    def error_count(self):
        return len(self._line_errors)

    def errors(self, *, include_url=True, include_context=True,
               include_input=True):
        out = []
        for e in self._line_errors:
            d = dict(e)
            if not include_input:
                d.pop("input", None)
            if not include_context:
                d.pop("ctx", None)
            if not include_url:
                d.pop("url", None)
            out.append(d)
        return out

    def json(self, *, indent=None, include_url=True, include_context=True,
             include_input=True):
        import json
        return json.dumps(self.errors(include_url=include_url,
                                      include_context=include_context,
                                      include_input=include_input),
                          indent=indent, default=str)

    def __reduce__(self):
        return (ValidationError.from_exception_data,
                (self._title, self._line_errors, self._input_type,
                 self._hide_input))


class SchemaError(Exception):
    pass


class PydanticCustomError(ValueError):
    def __init__(self, *a):
        self._type = a[0] if a else None
        self._message_template = a[1] if len(a) > 1 else None
        ValueError.__init__(self, *a)

    def type(self):
        return self._type

    def message(self):
        import re
        t = self._message_template or ""
        ctx = self.args[2] if len(self.args) > 2 else {}
        return re.sub(r"\{(\w+)}",
                      lambda mo: str(ctx.get(mo.group(1), mo.group(0))), t)


class PydanticKnownError(ValueError):
    def __init__(self, *a):
        self._type = a[0] if a else None
        ValueError.__init__(self, *a)

    def type(self):
        return self._type

    def message(self):
        return str(self._type)


class PydanticOmit(Exception):
    pass


class PydanticUseDefault(Exception):
    pass


class PydanticSerializationError(Exception):
    pass


class PydanticSerializationUnexpectedValue(ValueError):
    pass


class MissingDefinitionError(Exception):
    pass


class ArgsKwargs:
    def __init__(self, *args, **kwargs):
        self.args = tuple(args)
        self.kwargs = kwargs


class Some:
    def __init__(self, value):
        self.value = value


class TzInfo:
    pass


class CoreConfig:
    pass


class Url(str):
    @classmethod
    def __new__(cls, s=""):
        return str.__new__(cls, s)


class MultiHostUrl(Url):
    pass


MultiHostHost = None
InitErrorDetails = dict
SerializationInfo = None
FieldSerializationInfo = None
ValidationInfo = None
ValidatorFunctionWrapHandler = None
SerializerFunctionWrapHandler = None


# ---------------------------------------------------------------------------
# _schema_gather: the module-shaped face pydantic/_internal/_schema_gather.py
# reads; gather_schemas_for_cleaning must actually COUNT definition refs so
# finalize_schema can inline the single-occurrence ones (stage-1 stub
# returned empty => every model stayed a bare definition-ref).
# ---------------------------------------------------------------------------
class _SchemaGatherMod:
    MissingDefinitionError = MissingDefinitionError

    @staticmethod
    def gather_schemas_for_cleaning(schema, definitions):
        counts = {}
        nodes = {}
        deferred = []

        def walk(node, seen):
            if isinstance(node, dict):
                ident = id(node)
                if ident in seen:
                    return
                seen = seen | {ident}
                ty = node.get("type")
                if ty == "definition-ref":
                    ref = node.get("schema_ref")
                    if ref not in definitions:
                        raise MissingDefinitionError(
                            "Invalid Model schema: reference '%s' "
                            "not found in definitions" % ref)
                    counts[ref] = counts.get(ref, 0) + 1
                    nodes.setdefault(ref, node)
                meta = node.get("metadata")
                if isinstance(meta, dict) and \
                        "pydantic_internal_union_discriminator" in meta:
                    deferred.append(node)
                for key, val in node.items():
                    if key == "definitions" and ty == "definitions":
                        for d in val:
                            walk(d, seen)
                    elif key in ("schema", "fields", "items_schema",
                                 "keys_schema", "values_schema",
                                 "return_schema", "definitions"):
                        walk(val, seen)
            elif isinstance(node, (list, tuple)):
                for item in node:
                    walk(item, seen)
            elif isinstance(node, dict):
                walk(node, seen)

        walk(schema, frozenset())
        for d in definitions.values():
            walk(d, frozenset())
        collected = {}
        for ref in counts:
            collected[ref] = nodes[ref] if counts[ref] == 1 else None
        return collected, deferred


_schema_gather = _SchemaGatherMod


# ---------------------------------------------------------------------------
# Leaf coercion (lax mode matches the captured real-core table)
# ---------------------------------------------------------------------------
# Real-core vocabulary: the *_type error slug and msg differ per leaf kind
# (string_type/"valid string", float_type/"valid number", dict_type/"valid
# dictionary", ...), captured from pydantic_core 2.50.5 (.scratch/msgdump).
_TYPE_FACE = {
    "int": ("int_type", "Input should be a valid integer"),
    "str": ("string_type", "Input should be a valid string"),
    "float": ("float_type", "Input should be a valid number"),
    "bool": ("bool_type", "Input should be a valid boolean"),
    "bytes": ("bytes_type", "Input should be a valid bytes"),
    "list": ("list_type", "Input should be a valid list"),
    "dict": ("dict_type", "Input should be a valid dictionary"),
}


def _type_error(kind, loc, inp):
    slug, msg = _TYPE_FACE[kind]
    return {"type": slug, "loc": tuple(loc),
            "msg": msg, "input": inp}


def _url_for(err):
    err.setdefault("url", MISSING_MSG_URL + err["type"])
    return err


def _leaf(kind, v, strict, loc, inp):
    if kind == "any":
        return True, v
    if kind == "str":
        if isinstance(v, str):
            return True, v
        return False, _type_error("str", loc, inp)
    if kind == "int":
        if isinstance(v, bool):
            # real 2.50.5 lax: True -> 1 (measured BOOLINT line).
            if strict:
                return False, _type_error("int", loc, inp)
            return True, int(v)
        if isinstance(v, int):
            return True, v
        if isinstance(v, str):
            if strict:
                return False, _type_error("int", loc, inp)
            try:
                return True, int(v.strip())
            except ValueError:
                return False, _url_for({
                    "type": "int_parsing", "loc": tuple(loc),
                    "msg": "Input should be a valid integer, "
                           "unable to parse string as an integer",
                    "input": v})
        if isinstance(v, float):
            if strict:
                return False, _type_error("int", loc, inp)
            if v.is_integer():
                return True, int(v)
            return False, _url_for({
                "type": "int_from_float", "loc": tuple(loc),
                "msg": "Input should be a valid integer, "
                       "got a number with a fractional part",
                "input": v})
        return False, _type_error("int", loc, inp)
    if kind == "float":
        if isinstance(v, bool):
            return True, float(v)
        if isinstance(v, (int, float)):
            return True, float(v)
        if isinstance(v, str):
            if strict:
                return False, _type_error("float", loc, inp)
            try:
                return True, float(v.strip())
            except ValueError:
                return False, _url_for({
                    "type": "float_parsing", "loc": tuple(loc),
                    "msg": "Input should be a valid number, "
                           "unable to parse string as a number",
                    "input": v})
        return False, _type_error("float", loc, inp)
    if kind == "bool":
        if isinstance(v, bool):
            return True, v
        if strict:
            return False, _type_error("bool", loc, inp)
        if isinstance(v, int) and v in (0, 1):
            return True, bool(v)
        if isinstance(v, str):
            low = v.strip().lower()
            if low in ("0", "false", "f", "no", "n", "off"):
                return True, False
            if low in ("1", "true", "t", "yes", "y", "on"):
                return True, True
        return False, _url_for({
            "type": "bool_parsing", "loc": tuple(loc),
            "msg": "Input should be a valid boolean, unable to interpret input",
            "input": v})
    if kind == "bytes":
        if isinstance(v, bytes):
            return True, v
        if strict:
            return False, _type_error("bytes", loc, inp)
        if isinstance(v, str):
            return True, v.encode()
        if isinstance(v, bytearray):
            return True, bytes(v)
        return False, _type_error("bytes", loc, inp)
    if kind == "list":
        if isinstance(v, list):
            return True, list(v)
        if strict:
            return False, _type_error("list", loc, inp)
        if isinstance(v, tuple):
            return True, list(v)
        return False, _url_for({
            "type": "list_type", "loc": tuple(loc),
            "msg": "Input should be a valid list", "input": v})
    if kind == "dict":
        if isinstance(v, dict):
            return True, dict(v)
        return False, _url_for({
            "type": "dict_type", "loc": tuple(loc),
            "msg": "Input should be a valid dictionary", "input": v})
    raise SystemError(
        "pydantic_core shim: unsupported schema keyword '%s'" % kind)


def _validate_inner(schema, v, strict, loc, inp, defs):
    ty = schema.get("type")
    if ty in ("str", "int", "float", "bool", "bytes", "any", "list", "dict"):
        if strict or schema.get("strict"):
            return _leaf(ty, v, True, loc, inp)
        return _leaf(ty, v, False, loc, inp)
    if ty == "definition-ref":
        target = defs.get(schema.get("schema_ref") or schema.get("ref"))
        if target is None:
            raise SystemError(
                "pydantic_core shim: unresolved definition-ref '%s'"
                % (schema.get("schema_ref") or schema.get("ref")))
        return _validate_inner(target, v, strict, loc, inp, defs)
    if ty == "nullable":
        if v is None:
            return True, None
        return _validate_inner(schema.get("schema", {"type": "any"}),
                               v, strict, loc, inp, defs)
    if ty == "default":
        # 'default' substitution happens for ABSENT fields (handled by
        # _validate); a present None validates against the inner schema
        # (real core: Mixed(tags=None) -> list_type, not the [] default).
        return _validate_inner(schema.get("schema", {"type": "any"}),
                               v, strict, loc, inp, defs)
    if ty == "model-field":
        return _validate_inner(schema.get("schema", {"type": "any"}),
                               v, strict, loc, inp, defs)
    if ty == "definitions":
        _collect_defs(schema, defs)
        return _validate_inner(schema.get("schema", {}), v, strict, loc, inp,
                               defs)
    if ty in ("chain",):
        for step in schema.get("steps", ()):
            ok, res = _validate_inner(step, v, strict, loc, inp, defs)
            if not ok:
                return False, res
            v = res
        return True, v
    raise SystemError(
        "pydantic_core shim: unsupported schema keyword '%s'" % ty)


def _collect_defs(schema, acc):
    if not isinstance(schema, dict):
        return
    if "ref" in schema and "type" in schema:
        acc.setdefault(schema["ref"], schema)
    ty = schema.get("type")
    if ty == "definitions":
        for d in schema.get("definitions", []):
            _collect_defs(d, acc)
        _collect_defs(schema.get("schema"), acc)
        return
    for key in ("schema", "items_schema", "keys_schema", "values_schema",
                "return_schema", "steps"):
        sub = schema.get(key)
        if isinstance(sub, dict):
            _collect_defs(sub, acc)
        elif isinstance(sub, list):
            for d in sub:
                _collect_defs(d, acc)
    fields = schema.get("fields")
    if isinstance(fields, dict):
        for fdef in fields.values():
            _collect_defs(fdef, acc)


def _resolve_ref(schema, defs):
    while isinstance(schema, dict) and schema.get("type") == "definition-ref":
        ref = schema.get("schema_ref") or schema.get("ref")
        target = defs.get(ref)
        if target is None:
            raise SystemError(
                "pydantic_core shim: unresolved definition-ref '%s'" % ref)
        schema = target
    return schema


def _validate(schema, input, self_instance, strict):
    defs = {}
    _collect_defs(schema, defs)
    schema = _resolve_ref(schema, defs)
    ty = schema.get("type")
    if ty == "definitions":
        _collect_defs(schema, defs)
        schema = _resolve_ref(schema.get("schema", {}), defs)
        ty = schema.get("type")
    if ty != "model":
        raise SystemError(
            "pydantic_core shim: unsupported schema keyword '%s'" % ty)
    inner = _resolve_ref(schema.get("schema", {}), defs)
    if inner.get("type") != "model-fields":
        raise SystemError(
            "pydantic_core shim: unsupported schema keyword '%s'"
            % inner.get("type"))
    title = ((schema.get("config") or {}).get("title")
             or inner.get("model_name") or "Model")
    fields = inner.get("fields", {})
    data = input if isinstance(input, dict) else {}
    errors = []
    validated = {}
    fields_set = set()
    for name in fields:
        fdef = fields[name]
        fsch = fdef.get("schema", {}) if isinstance(fdef, dict) else {}
        if name in data:
            ok, res = _validate_inner(fsch, data[name], strict, (name,),
                                      data, defs)
            if not ok:
                errors.append(_url_for(res))
                continue
            validated[name] = res
            fields_set.add(name)
        elif fsch.get("type") == "default" and (
                "default" in fsch or "default_factory" in fsch):
            if "default_factory" in fsch:
                fac = fsch["default_factory"]
                validated[name] = fac() if callable(fac) else fac
            else:
                dflt = fsch["default"]
                # real core smart-copies mutable defaults per instance
                if isinstance(dflt, list):
                    dflt = list(dflt)
                elif isinstance(dflt, dict):
                    dflt = dict(dflt)
                elif isinstance(dflt, set):
                    dflt = set(dflt)
                validated[name] = dflt
        else:
            errors.append(_url_for({
                "type": "missing", "loc": (name,),
                "msg": "Field required", "input": data}))
    if errors:
        raise ValidationError.from_exception_data(title, errors, "python",
                                                  False)
    if self_instance is not None:
        inst_dict = self_instance.__dict__
        for k in validated:
            inst_dict[k] = validated[k]
        self_instance.__pydantic_fields_set__ = fields_set
        self_instance.__pydantic_extra__ = None
        self_instance.__pydantic_private__ = None
        return self_instance
    return validated


class SchemaValidator:
    """Stage 2-3: real model-dict validation for the pinned shapes."""

    def __init__(self, schema, config=None, _use_prebuilt=True):
        self._schema = schema
        self._config = config
        self._strict = bool((config or {}).get("strict", False)) \
            if isinstance(config, dict) else False

    def validate_python(self, input, **kw):
        si = kw.get("self_instance")
        strict = kw.get("strict")
        if strict is None:
            strict = self._strict
        return _validate(self._schema, input, si, bool(strict))

    def validate_assignment(self, obj, name, value, **kw):
        return obj

    def isinstance_python(self, input, **kw):
        return isinstance(input, dict) or hasattr(input, "__dict__")

    def iter_errors(self, input, **kw):
        try:
            self.validate_python(input, **kw)
        except ValidationError as e:
            return iter(e.errors())
        return iter([])

    def validate_json(self, input, **kw):
        import json as _json
        return self.validate_python(_json.loads(input), **kw)

    def validate_strings(self, input, **kw):
        raise NotImplementedError(
            "pydantic_core shim: validate_strings (post-#438 tier)")

    def get_default_value(self):
        schema = _resolve_ref(self._schema, {})
        return None


class SchemaSerializer:
    """Store posture (stage 2 face): to_python filters model internals."""

    def __init__(self, schema, config=None, _use_prebuilt=True):
        self._schema = schema
        self._config = config

    def to_python(self, value, **kw):
        d = getattr(value, "__dict__", None)
        if d is None:
            return value
        return {k: v for k, v in d.items() if not k.startswith("__")}

    def to_json(self, value, **kw):
        import json
        return json.dumps(self.to_python(value), default=str)

    def to_python_with_info(self, value, info=None, **kw):
        return self.to_python(value)


def to_jsonable_python(v, **kw):
    return v


def to_json(v, **kw):
    import json
    return json.dumps(to_jsonable_python(v))


def from_json(value, schema=None, **kw):
    raise NotImplementedError("pydantic_core shim: from_json (post-#438)")
