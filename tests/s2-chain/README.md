# tests/s2-chain — staged pydantic 2.14.1 chain probe (Plan 05 S2 leaf)

Proves the S2 wall (issue #20: `from pydantic import BaseModel` through
pydantic's PEP-562 lazy `__getattr__`) is GREEN on the engine: the staged
chain imports through S0/S1/S2 and instantiates a model (D stage), with
stdout byte-identical vs CPython 3.14.

## Staging (reproducible; NOT committed — upstream wheels)

```sh
SP=$PWD/logs-s2/sitepkg   # any dir; pass as ANTIPTYHONY_PATH
mkdir -p "$SP"
cp -R ~/.cache/uv/wheels-v6/pypi/pydantic/2.14.1-py3-none-any/pydantic "$SP/"
cp -R ~/.cache/uv/wheels-v6/pypi/pydantic/2.14.1-py3-none-any/pydantic-2.14.1.dist-info "$SP/"
cp ~/.cache/uv/wheels-v6/pypi/typing-extensions/4.16.0-py3-none-any/typing_extensions.py "$SP/"
cp -R ~/.cache/uv/wheels-v6/pypi/typing-inspection/0.4.5-py3-none-any/typing_inspection "$SP/"
cp -R ~/.cache/uv/wheels-v6/pypi/annotated-types/0.8.0-py3-none-any/annotated_types "$SP/"
# pure-py pydantic_core shim (committed here, shim/):
mkdir -p "$SP/pydantic_core"
cp shim/pydantic_core__init__.py        "$SP/pydantic_core/__init__.py"
cp shim/pydantic_core__pydantic_core.py "$SP/pydantic_core/_pydantic_core.py"
cp shim/pydantic_core__core_schema.py   "$SP/pydantic_core/core_schema.py"
```

## Run

```sh
# CPython ground truth
PYTHONPATH=$SP /opt/homebrew/bin/python3.14 probe_s2_chain.py
# antipythony
ANTIPTYHONY_PATH=$SP target/release/antipythony run probe_s2_chain.py
# stdout must be byte-identical; both RC=0, final line "DONE"
```

## Shim posture (probe-only, mirrors NEXT-T3-S2.5)

`pydantic_core` is a PURE-PY shim: real classes for
SchemaValidator/SchemaSerializer/ValidationError + a store-kwargs
`validate_python(self_instance=...)` that seeds `__pydantic_fields_set__`
BEFORE field assignment (the model's own `__setattr__` handler reads it);
core_schema members are real classes (`_is_protocol` set on the
Protocol-shaped Handler names — typing.py requires `_is_protocol` on
dynamic Protocol subclasses); `MissingDefinitionError` +
`gather_schemas_for_cleaning` return the GatherResult tuple shape. The
REAL pydantic_core extension surface remains Plan 10.04.
