# gh #438 design-enum — real pydantic_core extension shim
Leaf: design enumeration only. Worktree /Volumes/tmp/apwt/stretch-ladder @ ce85c1ef. Read-only on repo files.
Date: 2026-12-17. Companion detail files: gh438_ext_surface.txt, gh438_ext_hotpath.txt, gh438_probe_gap.txt, gh438_wheel.txt (same dir).

## (a) REAL pydantic_core 2.50.5 surface that pydantic 2.14.4 touches

Architecture note (matters more than any single symbol): the real pydantic_core on PyPI is a
PURE-PYTHON package dir — `__init__.py` (5,883 B), `core_schema.py` (175,868 B),
`_pydantic_core/__init__.pyi` — wrapping ONE native member
`_pydantic_core.cpython-<ver>-darwin.so` (4.5 MB, exports `_PyInit__pydantic_core`).
`from pydantic_core import X` hits pure Python; only `pydantic_core._pydantic_core` is a C extension.
Our current probe instead registers the WHOLE `pydantic_core` as one C extension.

### Import-time (pydantic/__init__ lazy loop + version.py + _internal/* top-levels)
- `__version__` — MUST equal `pydantic.version._COMPATIBLE_PYDANTIC_CORE_VERSION`
  = `'2.50.5'` for pydantic 2.14.4 (version.py:22, compared ==, raise **SystemError** at version.py:94).
  Editable-install exemption only on py>=3.13 — not applicable to a pinned wheel staging.
- `core_schema` (module; imported by 19 pydantic files) — the lazy `__getattr__` loop in
  pydantic/__init__.py getattr()s every same-module name, so the ENTIRE S1 marker list must exist
  or the whole lazy surface AttributeError-breaks (NEXT-T3.md ~L108-122).
- Names imported from `pydantic_core` directly (measured counts across staged pydantic 2.14.4):
  CoreSchema, SchemaValidator, SchemaSerializer, ValidationError, PydanticUndefined,
  PydanticUndefinedType, PydanticCustomError, PydanticKnownError, PydanticOmit,
  PydanticSerializationError, PydanticSerializationUnexpectedValue, MISSING, Some, Url,
  MultiHostUrl, MultiHostHost, ArgsKwargs, CoreConfig, InitErrorDetails, SerializationInfo,
  FieldSerializationInfo, ValidationInfo, SerializerFunctionWrapHandler,
  ValidatorFunctionWrapHandler, WhenUsed, to_jsonable_python, ComputedField,
  DefinitionReferenceSchema, from pydantic_core._pydantic_core import _schema_gather.
- `__all__` of real __init__.py (27): the above + CoreSchemaType, ErrorDetails, ModelFieldsSet†,
  PydanticUseDefault, SchemaError, TzInfo, UNSET†, from_json, to_json, build_profile.
  († UNSET/ModelFieldsSet are stale __all__ entries — AttributeError on real 2.50.5, no module
  `__getattr__` in pydantic_core/__init__.py; verified live.)
- MISSING is a `typing_extensions.Sentinel('MISSING')` INSTANCE defined in __init__.py;
  PydanticUndefined is an INSTANCE of PydanticUndefinedType — the probe currently registers both
  as exception CLASSES (identity checks `x is PydanticUndefined` pass either way, but
  `type(...)`/repr checks differ).

### Validator hot path (first BaseModel definition + instantiate)
- `SchemaValidator(schema: dict, config: dict|None = None, _use_prebuilt: bool = True)` —
  class is `[final]`; `nm -gU` shows the real .so exports only `_PyInit__pydantic_core`.
- ModelMetaclass → complete_model_class builds schema dict
  `{'type':'model','cls':cls,'schema':{'type':'model-fields','fields':{...model-field...},
  'model_name':...,'computed_fields':[]},'custom_init':False,'root_model':False,
  'config':{'title':name},'ref':'<module>.<qual>:<id>','metadata':{...}}` and stores
  `cls.__dict__['__pydantic_validator__']` + `__pydantic_serializer__` (SchemaSerializer,
  same ctor shape; to_python/to_json power model_dump/model_dump_json).
- `BaseModel.__init__` (main.py:280): `self.__pydantic_validator__.validate_python(data, self_instance=self)`
  — input positional, `self_instance` kw-only (confirmed in _pydantic_core .pyi).
  Full 2.50.5 signature: validate_python(input, *, strict, extra, from_attributes, context,
  self_instance, allow_partial, by_alias, by_name). NO get_core_schema method exists in 2.50.5.
- `ValidationError(ValueError)`: classmethod `from_exception_data(title, line_errors,
  input_type='python', hide_input=False)`, `.title`, `.error_count()`,
  `.errors(*, include_url, include_context, include_input)`, `.json(...)`, `__reduce__`.
  **Premise correction for #438**: instances have NO `.line`/`.col`/`.type` attrs and there is
  NO `from_json` classmethod in 2.50.5 — line/col appear as keys inside errors() dicts only for
  JSON-input errors. (Live-verified; the issue/NEXT-T3 wording is stale.)
- core_schema dict-builder functions pydantic actually calls building a model schema:
  model_schema, model_fields_schema, model_field, int_schema, str_schema, any_schema,
  with_default_schema, definitions_schema, definition_reference_schema, plus ~140
  `core_schema.CoreSchema` type-annotation refs and the *typed-dict* surface
  (ModelField, DataclassField, ComputedField, ArgumentsParameter, TaggedUnionSchema, ...).
- RARE for the demo path: validate_json/validate_strings/validate_assignment/isinstance_python/
  get_default_value, Some/ArgsKwargs/TzInfo, to_json/from_json/list_all_errors,
  `_recursion_limit`(255), build_profile('release'), build_info.

## (b) Real wheel / .so locations on this machine (exact)

| Artifact | Path | Size | Version |
|---|---|---|---|
| REAL 2.50.5 (cp311) + staged pydantic 2.14.4 | /Volumes/tmp/meept-voice-cloneproof/venv/lib/python3.11/site-packages/pydantic_core/_pydantic_core.cpython-311-darwin.so | 4,533,616 B | 2.50.5 |
| REAL 2.50.5 cp314 donor ×5 (uv cache) | /Users/caimlas/.cache/uv/archive-v0/{dLEqcrSoYH4Qnt0V,rF5h-p4JN5CvUrHu,JFB_bkGKKus4BsXq,DnJm1eKPcUbAs7sc,JXc6fCfF7ZtcZdGp}/...pydantic_core/_pydantic_core.cpython-314-darwin.so | 4,518,080 B | 2.50.5 |
| — best donor (unpackaged, sibling py+core_schema present) | /Users/caimlas/.cache/uv/archive-v0/JXc6fCfF7ZtcZdGp/pydantic_core/ | — | 2.50.5 |
| REAL 2.41.5 cp314 | /opt/homebrew/lib/python3.14/site-packages/pydantic_core/_pydantic_core.cpython-314-darwin.so (+ .pyi 44,927 B) | 4,203,664 B | 2.41.5 |
| REAL 2.41.5 cp312 (aider) | /opt/homebrew/Cellar/aider/0.86.2/libexec/lib/python3.12/site-packages/pydantic_core/ | 4,326,848 B | 2.41.5 |
| PROBE .so (NOT real; built from tests/ce-s1/pydantic_core.c; exports `_PyInit_pydantic_core`) | /Users/caimlas/git/antipythony/t3chat/deps/{pydantic_core,libpydantic_core}.so (+ identical copies in every .worktrees/ and /Volumes/tmp/apwt/*/ stretch-ladder-family worktree t3chat/deps) | 54,832 B | shim "2.50.1" |

~/Library/Caches: ZERO pydantic hits (all caching went through uv). No 2.50.x .whl file anywhere —
uv cache is hardlink-store only; wheels-v6 entries are symlinks into archive-v0. Only other wheel =
2.27.2 wasm32 (openwebui pyodide, unusable here).

## (c) ce dlopen seam: how APX_EXT_DIR resolves today (file:line, tree @ce85c1ef)

crates/ap-run/src/ce_bridge.rs (dlopen seam section, starts ~L3413):
- `dlopen_fullname` — L3418: `libc::dlopen(name, RTLD_NOW|RTLD_LOCAL)`.
- `ext_seam_exists(name)` — L3429: true if `ext_lib_candidates(name)` has a file OR
  `ap_ce::api::module_registered(name)` (nested ce modules — L3425 comment explicitly names the
  `pydantic_core._pydantic_core` / `.core_schema` nesting case).
- `ext_lib_candidates(name)` — L3437-3455: dir search order **`.` (cwd) → $APX_EXT_DIR (L3440) →
  script_dir()** (ap-run records the running script's dir at startup via `set_script_dir`, L3458,
  OnceLock SCRIPT_DIR). Per dir: `lib<name>.so` then `<name>.so` — name used verbatim, so a
  dotted module name never matches a file; nested modules are reached only via module_registered.
- `ext_lib_exists` — L3469 (public probe used by the dotted import walk).
- `ensure_loaded(name)` — L3482: first existing candidate → dlopen → `dlsym("PyInit_<name>")`
  (L3513) → run init → module registration; failures set err state ImportError
  ("dlopen ...: <dlerror>" / "has no PyInit symbol"). `APX_CE_TRACE=1` logs each hop.
- CLI side: crates/ap-cli/src/build_ext.rs L162-168 — output convention: `-o` wins, else
  `$APX_EXT_DIR/lib<name>.so` when APX_EXT_DIR is set.
- T4 leaf env that got the probe imported green:
  `ANTIPTYHONY_PATH=<site-packages> APX_EXT_DIR=<ext> APX_GC_THRESHOLD=100000000` (NEXT-T4.md).

## (d) Gap list: real 2.50.5 face vs tests/ce-s1/pydantic_core.c today (1,155 lines)

Probe HAS: `__version__="2.50.1"` (L1061), `build_profile="release"`, full S1 marker list,
SchemaValidator/SchemaSerializer/Model/Url/MultiHostUrl/CoreConfig behavioral types, ~11 inert
types, 6+ exception classes, ~90 core_schema factory fns + Protocol-minting `__getattr__`
(cs_protocol_type, L366) + 95 eager type names, nested `_pydantic_core` (+ `_schema_gather`
stub returning `({},{[]})`), to_jsonable_python/to_json, apply_validators (NotImplementedError).

GAPS, blocking order:
1. **VERSION MISMATCH — cheapest wall**: probe says "2.50.1"; pydantic 2.14.4 pins
   `_COMPATIBLE_PYDANTIC_CORE_VERSION='2.50.5'` with `==` → **SystemError at version.py:94**.
   Even NEXT-T3's own text says the pin must match. One-line C fix; alone it unblocks
   pydantic.version and gets `import fastapi` past W6 into pydantic body import.
2. **ValidationError is inert**: no `from_exception_data`, no `.errors()`, no `.title`,
   no `.json()`, no `__reduce__`, no error_count. Probe's SchemaValidator never raises it with
   data — every pydantic failure path (`ValidationError.from_exception_data(...)` in
   _validate_core / main.py except-clauses) dies. (Note: issue premise's `.line`/`.col` attrs
   don't exist on real 2.50.5 either — build only the real face.)
3. **validate_python is pass-through/identity** (with self_instance+dict it setattrs and fabricates
   `__pydantic_fields_set__/__pydantic_extra__/__pydantic_private__`, no coercion) and
   `validate_json`/`validate_strings` are ALIASES with no parsing; `iter_errors` always `[]`;
   `isinstance_*` always True. SchemaValidator.__init__ just stores args[0] as `.schema` —
   the model/model-fields/model-field/leaf schema dict is never interpreted.
4. **Sentinel shape**: PydanticUndefined/MISSING are exception CLASSES, real ones are singletons
   (instances); `type()`/repr-sensitive code (e.g. errors on default display) diverges.
5. **SchemaSerializer is a json.dumps/py dict dump** — model_dump/model_dump_json wrong.
6. **core_schema factories emit `{"type": kind}` marker dicts**, not the real typed builder dicts
   with validation_alias/serialization_alias/frozen/metadata slots — fine for pydantic import
   (it mostly treats them as opaque TypedDicts) but wrong payloads reach SchemaValidator once (3)
   is real.
7. Missing surface (minor, cheap adds): PydanticUseDefault, SchemaError, CoreSchemaType,
   ErrorDetails, TzInfo, from_json, list_all_errors, build_info, _recursion_limit,
   `__all__` fidelity; real `.pyi` (at /opt/homebrew/lib/python3.14/site-packages/pydantic_core/_pydantic_core.pyi)
   is the reference face for signatures.
8. Architecture gap vs reality: real package = pure-py `__init__.py`+`core_schema.py` + native
   `_pydantic_core`; seam supports exactly this nesting (ce_bridge.rs:3425) — today's single-big-
   extension shape is a divergence we can drop.

## (e) Build-order recommendation

**Stage 0 (≈1 line, import-time unblock)**: set probe `__version__="2.50.5"` to match the pinned
pydantic being staged (and add a build-time pairing: probe version constant MUST equal the staged
pydantic's `_COMPATIBLE_PYDANTIC_CORE_VERSION` — otherwise every pydantic bump re-breaks).
Result: fastapi → pydantic fully imports (this subset is import-time ONLY: pydantic/__init__
lazy loop, version gate, _internal top-level getattr).

**Stage 1 (preferred restructure, mostly deletion)**: stage the REAL pure-py members as ordinary
Python — `pydantic_core/__init__.py` + `core_schema.py` (175 KB, from the uv-cache donor or the
cp311 venv copy — both 2.50.5, pure, passes APX-CEXT purity) — and shrink the C extension to
`_pydantic_core` + register nested `pydantic_core._pydantic_core` via the existing seam hook
(ce_bridge.rs:3425 already anticipates this; `from pydantic_core._pydantic_core import *` names
then come from real Python code). Kills probe gaps 6 and most of the ~90-factory/95-type surface
for free; the shim's C budget goes 100% into the native class face. Fallback if staging must stay
single-extension: keep today's shape, patch `__all__` + sentinel instances (gaps 4, 7).

**Stage 2 (BaseModel DEFINABLE, still not validating)**: real-behavior constructors that accept
what complete_model_class passes — SchemaValidator(schema, config, _use_prebuilt) +
SchemaSerializer(same) storing the dict (no schema compile yet); sentinel instances; make
ValidationError a real ValueError subclass with the 2.50.5 face (from_exception_data classmethod,
.title property, errors()/json()/error_count()/__reduce__) even if errors() initially only
replays stored line_errors. This is what most pydantic *class-body* code paths touch.

**Stage 3 (BaseModel USABLE — instantiate+validate, the #438 acceptance bar)**: implement
validate_python against the model schema dict: walk model→model-fields→model-field→leaf,
handle with_default_schema (defaults + `__pydantic_fields_set__`), coerce the primitive leaves
int/str/float/bool/bytes/list/dict/any + is_instance fallback, unknown-field/missing-field errors,
populate `self.__dict__`, and on failure raise `ValidationError.from_exception_data(title,
line_errors, 'python', False)` producing the exact errors() dict shape
`{'type','loc','msg','input','url':'https://errors.pydantic.dev/<ver>/v/<type>'}`.
`M(x=1)` succeeds, `M(x='bad')` raises with .errors(). Everything else (validate_json,
assignment validation, serializer fidelity, Url/MultiHostUrl semantics, TzInfo) is post-#438
tier — order within it: validate_json → real to_python/to_json → PydanticKnownError/error
catalog → network types.

Key risks for the impl leaf: (i) the module `__getattr__` loop means Stage-0/2 attribute
completeness is pass/fail, not graceful; (ii) schema-dict interpretation in C is the real cost —
budget Stage 3 ≈ the entire issue; (iii) GC re-entrancy wall W5 (NEXT-T4) still needs
APX_GC_THRESHOLD workaround during these imports; (iv) pydantic 2.12.5/2.41.5 pair also on box —
do NOT test the 2.50.5 pin against the 2.41.5 site-packages.
