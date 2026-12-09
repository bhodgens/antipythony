# Idle-capacity stdlib surface sweep — 2026-12-09

Byte-exact `dir()`-surface + behavioral differential of the vendored stdlib in the
antipythony release binary against the live CPython 3.14.7 oracle on this host.

- **Binary**: `/Users/caimlas/git/antipythony/.worktrees/main-land/target-r20/release/antipythony`
  sha256 `9577414cfc81d0849cc03a22932ed220b077b4216449bc2447420d4a70c55790`
  (mtime 2026-12-09 12:44 MST; origin/main tip content `7fbd7e53` at sweep time). No cargo builds run.
- **Oracle**: python3.14 = CPython 3.14.7, macOS aarch64.
- **Method**: for each module, `import m; {n: type(getattr(m, n)).__name__ for n in dir(m)}`
  serialized JSON from both runtimes and diffed byte-exactly (name sets + kinds);
  plus per-module behavioral one-liner snippets (stdout + exception compare).
  Probes run from `/Volumes/tmp` cwd; harness + scripts in `/Volumes/tmp/wt-stdlib-sweep/.scratch/`.
- **Noise policy**: `__doc__`/`__file__`/`__loader__`/`__builtins__`/`__cached__`/
  `_ap_vendored_augmented` differences are counted in the systemic issue, not per-module
  (they hit essentially every vendored module).
- **Modules audited**: 75 (63 from the lane brief + ast, contextlib, difflib, hmac,
  colorsys, shlex, pprint, queue, zipfile, tokenize, linecache, bdb, sched, timeit,
  bdb-family extras, stat, numbers, opcode, getopt, gettext, ipaddress, quopri,
  mimetypes, pkgutil, selectors, importlib.metadata).

## Result

- **17 modules CLEAN** (byte-identical surface modulo the systemic noise classes):
  colorsys, copy, copyreg, getopt, gettext, glob, ipaddress, mimetypes, numbers,
  pkgutil, platform, pprint, selectors, shutil, textwrap, token, traceback.
- **58 modules with gaps** -> one issue per module (#269–#326) + one systemic
  cross-cutting issue (#327).

## Issues filed (per module)

| Module | Issue | Headline gaps |
|---|---|---|
| abc | #269 | 8 native-bridge names kind `function` vs `builtin_function_or_method` |
| ast | #270 | missing TypeVar/TypeVarTuple/ParamSpec/TypeIgnore/type_param; leaks _dump_impl/_n/sys/_ast_mod |
| base64 | #271 | 26 private _b32*/_a85*/_b85*/_z85* names + __all__ absent |
| bdb | #272 | `E` is `events` kind not SimpleNamespace |
| binascii | #273 | 12 names kind `function` vs builtin |
| calendar | #274 | `repeat` kind |
| codeop | #275 | compile_command returns `<code>` repr vs `code` |
| collections | #276 | 18 private names missing (deque native face); UserDict/List/String/ChainMap kind ABCMeta |
| configparser | #277 | `_ChainMap` kind + read_string crashes: TypeError expected string... got 'object' |
| contextlib | #278 | `deque` kind |
| csv | #279 | Dialect/Sniffer/excel/excel_tab/unix_dialect/Error/StringIO/__all__ absent; leaks _Reader/_Writer/_parse_line/re; reader error-type divergence |
| dataclasses | #280 | leaks __dataclass_HAS_DEFAULT_FACTORY__/__dataclass_builtins_object__ |
| datetime | #281 | missing datetime_CAPI; leaks sys |
| decimal | #282 | __version__/__libmpdec_version__ missing; 4 context fns kind; leaks _pydec_mod/_sys |
| difflib | #283 | get_close_matches crashes: TypeError 'NoneType' object is not callable |
| enum | #284 | leaks _builtin_type_names; `type(Enum)` repr `<enum 'EnumType'>` vs `<class 'EnumType'>` |
| fnmatch | #285 | _re_setops_sub kind |
| fractions | #286 | matcher kinds; `float(Fraction(1,4))` crashes TypeError 'object' |
| functools | #287 | reduce/cmp_to_key/get_cache_token kind; RLock/itemgetter/_lru_cache_wrapper kind |
| hashlib | #288 | 16 constructor kinds; _hashlib/__all__/openssl hooks missing |
| heapq | #289 | 15 heap*-fn kinds |
| hmac | #290 | _hashopenssl/_hmac/_functype NoneType; leaks `x` |
| importlib.metadata | #291 | _collections/_functools/_itertools missing; starmap kind |
| inspect | #292 | attrgetter/Format/iskeyword kinds; **signature() drops annotation + default `-> str`** |
| io | #293 | 10 kind divergences (IOBase family ABCMeta vs type, open kind); __all__/__author__ |
| itertools | #294 | 20 iterator-kind divergences; _tee/_grouper/_tee_dataobject |
| json | #295 | JSONDecoder kind function; _default_decoder/_default_encoder/__version__/__path__ |
| keyword | #296 | iskeyword/issoftkeyword kind |
| linecache | #297 | cache entry shape: cache[file] miss in binary (tuple layout differs) |
| math | #298 | all 57 functions kind `function` vs `builtin_function_or_method` |
| opcode | #299 | _nb_ops/_intrinsic_1_descs/_intrinsic_2_descs/_special_method_names NoneType; stack_effect kind |
| operator | #300 | 47 dunder names (__add__/__eq__/...) + _abs missing; 57 kinds |
| os | #301 | 15 private names missing (_Environ/_wrap_close/_fwalk*); environ/environb plain dict vs _Environ; 154 kinds; leaks _readlink_flags |
| pathlib | #302 | pwd/grp NoneType; S_IS* kinds; chain kind |
| pickle | #303 | PickleBuffer missing (roundtrip crashes getbuffer); 7 kinds; leaks `x` |
| queue | #304 | `time` module binding missing; 3 kinds |
| quopri | #305 | a2b_qp/b2a_qp kind |
| random | #306 | 19 kinds (method vs function on bound Random methods) |
| re | #307 | 9 private submodules missing (_parser/_compiler/_sre...); RegexFlag members plain int; _cache plain object |
| reprlib | #308 | get_ident/islice kind |
| sched | #309 | _time kind; `count` type vs function |
| secrets | #310 | SystemRandom/randbits/_sysrand missing; leaks rng/_hmac/_os |
| shlex | #311 | **shlex.split returns [] (parsing broken)**; quote matches |
| signal | #312 | Signals member lookup crashes ('object' not integer); 10 native-fn kinds; leaks _globals/_wraps |
| stat | #313 | 13 S_IS*/filemode kinds |
| statistics | #314 | **whole module absent: ModuleNotFoundError** |
| string | #315 | _TemplatePattern/_sentinel_dict/_string/__all__/__path__ missing; leaks _ap_raise_keyerror |
| struct | #316 | Struct/pack-family kinds; _clearcache/__all__ missing |
| tempfile | #317 | SpooledTemporaryFile kind; _once_lock/_allocate_lock kinds |
| timeit | #318 | default_timer/_globals kind; **default_timer identity wrong (time namespace not perf_counter)** |
| tokenize | #319 | lookup/_builtin_open kind; **untokenize drops the trailing '' token (roundtrip loss)** |
| types | #320 | CapsuleType missing; leaks `mappingproxy` |
| typing | #321 | 15 TypeVar/NoDefault kinds; _Func missing; leaks _any_repr |
| uuid | #322 | **53 names missing incl. public getnode/uuid6/uuid7/uuid8/SafeUUID/NIL/MAX/main**; RESERVED_*/RFC_4122 wrong type (int vs str); leaks _NS*1..2 mangled names; **uuid3/uuid5 HANG >90s** |
| warnings | #323 | _Lock/_acquire_lock/_release_lock missing; warn/warn_explicit kinds |
| weakref | #324 | 7 kinds (proxy/finalize/Weak*Dictionary...) |
| zipfile | #325 | ZipExtFile/_ZipWriteFile kinds; **zip read path crashes 'bad char in struct format'** |
| zlib | #326 | compressobj/decompressobj kinds; _ZlibDecompressor missing |
| (systemic) | #327 | builtin-kind minting, module dunders (__doc__/__file__/__loader__/__all__), vendored re-exec name binding |

## Loudest behavioral divergences (all filed in the module issues above)

1. `statistics` does not import at all (#314).
2. `uuid.uuid3`/`uuid.uuid5` hang the runtime >90s (#322).
3. `shlex.split` returns `[]` for any input (#311).
4. `difflib.get_close_matches` crashes `TypeError: 'NoneType' object is not callable` (#283).
5. `zipfile.ZipFile.read` crashes `bad char in struct format` (#325).
6. `pickle.dumps`/`loads` crash on `PickleBuffer.getbuffer` (protocol 5 path) (#303).
7. `configparser` section read crashes regex TypeError (#277).
8. `fractions` float() conversion crashes (#286).
9. `inspect.signature` drops annotations and `-> return` (#292).
10. `signal.Signals` member access crashes (#312).

## Not filed / out of scope

- `shutil` is listed in the brief's already-green set and re-verified clean here.
- `json`/`re`/`math` etc. behavioral cores match (dumps/loads, sub/findall, sqrt/gcd
  all byte-identical); only kinds/privates diverge — see per-module issues.

Probe artifacts: `/Volumes/tmp/wt-stdlib-sweep/.scratch/` (results.jsonl = full raw
diff for all 75 modules; gaps.json = classified gaps).
