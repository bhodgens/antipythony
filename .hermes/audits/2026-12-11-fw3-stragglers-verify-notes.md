# fw3 verification notes (2026-12-11, oracle 3.14.7, binary /Volumes/tmp/aptarget/fw3-str/release/antipythony on dee7a27c)

## Landed-face verification results
- enum: BYTE-EXACT face (64 names)
- configparser: BYTE-EXACT (49)
- warnings: BYTE-EXACT kind map (56); filters non-empty at import; _warnings face rows byte-match oracle
- abc (#269): the 8 kind rows byte-exact; residual rows are module-identity dunders (__cached__/__loader__ - class 2 C-accel face family, pre-existing systemic)
- pydoc/socketserver/subprocess/email.feedparser/xmlrpc.client: BYTE-EXACT
- _weakref: ReferenceType/ProxyType/CallableProxyType now type (landed); residual __doc__/__spec__/__package__ rows (C-accel dunder family)
- _ast: leaks NodeTransformer/NodeVisitor/dump/walk/iter_child_nodes/iter_fields PRUNED and landed; TypeIgnore/type_param seeded; residual face rows: _convert/_singleton/_NODE_TABLE/_OP_INSTANCES/_op_singletons/from_native/_name/__file__/__cached__/__builtins__ (from_native+_NODE_TABLE deliberately kept - compile() depends)
- faulthandler: kind rows byte-exact post-57392611; residual = module-identity dunders + _enabled row

## NEW findings (not in any open issue)
1. http.client (NEW gap vs #346's verdict): oracle module carries 5 HTTPStatus-ALIAS rows
   (URI_TOO_LONG/CONTENT_TOO_LARGE/IM_A_TEAPOT/RANGE_NOT_SATISFIABLE/UNPROCESSABLE_CONTENT)
   that our vendored http/__init__.py shim lacks: CPython 3.14 added the RFC-9110-rename
   aliases INTO the enum (REQUEST_URI_TOO_LONG = URI_TOO_LONG etc). Root: the vendored
   http/__init__.py DEVIATION shim (enum custom-__new__ gap) re-declares the members
   WITHOUT the 3.14 alias rows, so `from http import *`/dir(http.client) misses them.
   NOT the same rows #346 landed. dir-level only; status ints still correct.
2. time.struct_time kind: module attr answers builtin_function_or_method; oracle = type
   (<class 'time.struct_time'>). Instance face is exact. isinstance(st, time.struct_time)
   raises TypeError (module attr is a marker, not a type). Not covered by #346's landed rows.
3. ast_getattr_leak_fence red on fw3 tip: RSS 520MB > 512MB fence cap (852s run) - the
   sweep/face fix landed @57392611 (from_native/_NODE_TABLE intentionally kept on the
   face for compile()) plausibly added retained material to the fence probe; or
   ~16ac2a06 warnings-priming added the filters dicts. Needs a dedicated attribution
   run (fence red = documented product-behavior question, not a setup error).
