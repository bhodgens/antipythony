# Stdlib-agent finding re-verification — issue drafts

Pin verified: HEAD `0df50997acb950cb95d60d767448a843e49d38c4` (detached, clean) in
worktree `bughunt-20261201-two-weeks/stdlib`.
Source: `.hermes/audits/2026-12-01-stdlib-agent-report.md`.
No cargo/build/test/antipythony execution was performed for these verifications —
the findings are source-confirmed at HEAD. The audit report states no live probe
was run for any product finding; that honesty is preserved below.

Status legend: OPEN / FIXED / PARTIAL / DUPLICATE / UNCERTAIN.

---

## Issue 1 — lxml: successful findtext self-deadlocks on the document mutex

**Title:** `lxml findtext self-deadlocks: MutexGuard held across match re-locks doc`

**Summary.** `Element.findtext()` on a non-empty match acquires the document's
`std::sync::Mutex<LxDoc>` twice in one statement: the `match` scrutinee borrows a
temporary guard that lives for the whole match, and the `findtext` arm calls
`doc.lock()` again on the same non-reentrant mutex. The old `RefCell` allowed the
nested immutable borrow; the weak-type audit converted both to exclusive locks, so
the re-lock now hangs. `find`/`findall`/`iterfind` are unaffected (they never
re-lock inside the arm). A missing-node probe does not hit the second lock.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/lxml.rs:2793` — `match xpath_eval(&doc.lock().unwrap_or_else(...), idx, &expr) {`
  (temporary `MutexGuard` borrowed for the full match scope).
- `crates/ap-run/src/lxml.rs:2799` — `&doc.lock().unwrap_or_else(...)` inside the
  `if fname == "findtext"` arm (second lock on the same mutex).
- Type: `crates/ap-run/src/lxml.rs:136` — `pub struct SharedDoc(pub Arc<std::sync::Mutex<LxDoc>>)` (non-reentrant).
- Dispatch into this path: `crates/ap-run/src/builtins_modules.rs:20200-20201`
  (`__ap_lxml__.<name>` → `crate::lxml::call_elem`).

**Trigger.**
```python
from lxml import etree
r = etree.fromstring('<r><a>value</a></r>')
print(r.findtext('a'))   # expected 'value'; predicted hang
```

**Evidence.** `findtext` is exposed in the element method list and routed to
`call_elem` (builtins_modules.rs:20200-20201). `SharedDoc` derefs to a
`std::sync::Mutex<LxDoc>`; the guard temporary from the scrutinee at lxml.rs:2793
is not dropped until the end of the match statement, so the arm re-lock at :2799
deadlocks. The prior `Arc<RefCell<LxDoc>>` form permitted nested read borrows;
`ed8564e1a` (2026-11-28, compiler-proven Send/Sync weak-type fix) changed this.
No live probe was run; the hang was not experimentally measured.

**Provenance.** Introduced by `ed8564e1a` (2026-11-28). Test coverage gap:
`crates/ap-run/tests/lxml_differential.rs:171-178` covers `find`/`findall`, and no
`findtext(` occurrence exists in that file.

**Suggested fix.** Evaluate the XPath in an explicit inner scope so its guard drops
before the match arms run; then take one fresh guard for string extraction, or hold
one explicit guard for the whole block and reuse it without re-locking. Add a
bounded nonempty-match `findtext` regression.

**Revisit conditions.** Re-verify if `SharedDoc` switches to a reentrant/refcount
lock, or if the `xpath_eval` borrow site is refactored to return owned nodes before
string extraction.

---

## Issue 2 — UTF-8 decoder rejects valid U+D000–U+D7FF (every 0xED lead treated as surrogate)

**Title:** `UTF-8 decode rejects valid U+D000-U+D7FF: 0xED lead always a surrogate`

**Summary.** The surrogate-aware UTF-8 decoder sets `cp_opt = None` for **every**
`0xED` lead byte, but only `ED A0..BF` is surrogate territory. `ED 80..9F` encodes
ordinary valid scalars U+D000–U+D7FF, which CPython decodes under strict/replace/
ignore/surrogatepass. The later surrogatepass special case also only admits
`A0..BF`, so no branch restores the valid range: strict raises, replace emits
replacement characters, ignore silently drops valid text.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/surr_codec.rs:388-393` — `if x == 0xED { (3, None) }` (unconditional).
- `crates/ap-run/src/surr_codec.rs:431-435` — surrogatepass arm bounded to `0xA0..=0xBF`.
- Route: `crates/ap-run/src/methods.rs:2763-2765` (`bytes.decode('utf-8', errors)` → `decode_utf8`);
  `_codecs.utf_8_decode` also reaches the same engine.

**Trigger.** `b'\xed\x80\x80'.decode('utf-8')` (expected `'\ud000'`), and any UTF-8
round trip of `chr(0xd000)`.

**Evidence.** The `x == 0xED` branch comment generalizes a surrogate-only probe
(`b"\xed\xa0"`) to every ED lead. Only `ED A0..BF` is a surrogate unit; `ED
80..9F` must decode as an ordinary 3-byte scalar. Boundary round trips D000, D7FF
(valid) and D800, E000 (boundary) through `bytes.decode` and `codecs.decode`.
No live probe was run at HEAD (report reference-only CPython 3.14.7 result:
`ed8080`→`\ud000` and `ed9fbf`→`\ud7ff` under strict/replace/ignore/surrogatepass).

**Provenance.** Introduced by `f0c629d04` (2026-11-20, `V016 (3/4): ap-run
surrogate-aware codec engine + WTF-8 runtime fixes`). Distinct from GH #86
(utf-7/ISO-2022/HZ residuals) — this is the utf-8 decoder. Existing surrogate
tests (`bughunt_surrogate_repr.rs:90-115`, `V048-surrogate-strings.py:39-47`)
exercise ED A0 forms, not the valid ED 80–9F range.

**Suggested fix.** Validate the decoded scalar and the ED second-byte bounds, not
the lead byte alone: only `0xED` with second byte `0xA0..=0xBF` is surrogate; the
`0x80..=0x9F` range decodes normally. Add D000/D7FF/D800/E000 boundary round trips.

**Revisit conditions.** Re-check if the decoder is replaced by a table-driven or
`std::str`-based path; re-run the boundary round trips there.

---

## Issue 3 — Decoder error handlers replace/accept errors CPython rejects

**Title:** `Codec decode handlers replace/accept errors CPython rejects`

**Summary.** On the decode side, `handler_known` accepts encode-only handlers
(`xmlcharrefreplace`, `namereplace`), after which the UTF-16/32 fallback arms fold
them into replacement characters instead of raising the CPython `TypeError`.
`surrogateescape` maps every byte (including ASCII `00`) to `DC00+byte`, whereas
CPython only rescues bytes `80..FF` and raises on an unrescuable ASCII byte. UTF-8
`surrogatepass` replaces an invalid byte with U+FFFD where CPython raises
`UnicodeDecodeError`.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/surr_codec.rs:64-75` — `handler_known` includes `xmlcharrefreplace`/`namereplace` (encode-only).
- `crates/ap-run/src/surr_codec.rs:514-518` — utf-8 surrogatepass invalid-byte arm → `0xFFFD` (no raise).
- `crates/ap-run/src/surr_codec.rs:629-640` — utf-16 lone-high-surrogate fallback `_ => 0xFFFD`.
- `crates/ap-run/src/surr_codec.rs:669-680` — utf-16 lone-low-surrogate fallback.
- `crates/ap-run/src/surr_codec.rs:712-725` — utf-32 truncated tail fallback.
- `crates/ap-run/src/surr_codec.rs:769-783` — utf-32 bad-code-point fallback.
- surrogateescape ASCII mapping: `surr_codec.rs:586`, `:635-638`, `:675-678`, `:720-723`, `:777-780`.

**Trigger / source-predicted vs CPython 3.14.7 (reference).**
| Expression | Source predicts | CPython reference |
|---|---|---|
| `b'\xff'.decode('utf-8','surrogatepass')` | U+FFFD success | UnicodeDecodeError |
| `b'\x00'.decode('utf-16-le','surrogatepass')` | U+FFFD success | UnicodeDecodeError: truncated data |
| `b'\x00\xd8'.decode('utf-16-le','surrogateescape')` | `\udc00`+`\udcd8` success | UnicodeDecodeError |
| `b'\x00\xd8'.decode('utf-16-le','xmlcharrefreplace')` | U+FFFD success | TypeError: don't know how to handle UnicodeDecodeError in error callback |
| `b'\x00\x00\x11\x00'.decode('utf-32-le','surrogatepass')` | U+FFFD success | UnicodeDecodeError: code point not in range(0x110000) |

**Evidence.** The dispatch at methods.rs:2763-2801 reaches these UTF engines.
`handler_known` treats encode-only callbacks as known names, then the UTF-16/32
fallbacks collapse them to replacement characters; only the utf-8 arm at
`:520-527` raises the `TypeError`. No live probe was run at HEAD (reference
results above are the report's CPython 3.14.7 observations).

**Provenance.** Introduced by `f0c629d04` (2026-11-20); `1c54a8718` changed
carriers without correcting handler decisions. Related to, but not covered by,
GH #86 (utf-7/ISO-2022/HZ).

**Suggested fix.** Implement each handler's error-type/range contract:
`surrogatepass` preserves correctly encoded surrogate units but raises on arbitrary
malformed input; reject encode-only callbacks on decode; `surrogateescape` rescues
only `80..FF` and raises otherwise. Test malformed input × each supported handler,
not just successful surrogate round trips.

**Revisit conditions.** Re-check whenever the decode handler table is refactored to
a per-codec struct.

---

## Issue 4 — SourceFileLoader.exec_module replaces the module namespace instead of executing into it

**Title:** `SourceFileLoader.exec_module discards the supplied module namespace`

**Summary.** `exec_module_file` / `load_into` unconditionally allocate a fresh
`PyDict` and swap it into `module.module_ns` before (and again after) execution.
Existing globals disappear, old `__dict__` aliases stop tracking the module,
preexisting functions' globals still reference the detached old dict, and the
caller's `__spec__` is replaced by the minimal newly minted spec. A source body
should see a preseeded global, and reexecuting a populated module should preserve
names the new body does not overwrite.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/importer.rs:755` — `let ns = PyDict::new();` in `load_into`.
- `crates/ap-run/src/importer.rs:1921-1924` — pre-exec `*m.module_ns ... = Some(loaded.ns.clone())`.
- `crates/ap-run/src/importer.rs:1930-1932` — post-exec re-share of `loaded.ns`.
- Public caller: `crates/ap-run/src/builtins_modules.rs:24800` (`exec_module` → `exec_module_file`).

**Trigger.**
```python
import importlib.machinery as M
spec = M.ModuleSpec('m', M.SourceFileLoader('m', 'm.py'))
m = importlib.util.module_from_spec(spec)
m.seed = 42
old = m.__dict__
spec.loader.exec_module(m)
# m.py body: `answer = seed + 1`
print(m.answer, old is m.__dict__, 'seed' in old)
```
Expected (CPython): `42`, `True`, `True`. Given the source: the fresh dict replaces
`m.__dict__`, `seed` is gone, `answer` raises `NameError`.

**Evidence.** `load_into` allocates `PyDict::new()` (importer.rs:755) and populates
`__name__/__file__/__package__/__doc__/__spec__/__path__`; `exec_module_file`
installs that dict into `m.module_ns` at :1922-1924 and again at :1930-1932. There
is no merge or reuse of the supplied namespace. No live probe was run at HEAD
(report reference-only: SourceFileLoader on the vendored colorsys source returned
`old_dict is m.__dict__ == True`, `m.seed == 42`, `m.__spec__ is spec == True`).

**Provenance.** Introduced by `a54a9969a` (2026-11-23, real importlib loader
surfaces). Distinct from GH #77 (`exec(code, globals, locals)` default-arg name
resolution via LOCALS) — different site (builtin `exec` vs loader `exec_module`),
though the same dict-injection theme. Existing `tests/ce-s1/*_driver.py` uses load
fresh modules, not a prepopulated namespace.

**Suggested fix.** Pass the target module dictionary into loading/frame/registry
setup and execute into it; preserve existing globals and caller metadata
(`__spec__`). Add regression: module dict identity + old-function globals identity
before/after reexecution, plus a body that consumes a preseeded global.

**Revisit conditions.** Re-check if `exec_module` is reimplemented on top of a
namespace-injecting helper shared with `exec()`.

---

## Issue 5 — Pre-exec ModuleSpec has package polarity reversed and blocks later enrichment

**Title:** `ModuleSpec polarity reversed pre-exec + attach_module_spec early-return`

**Summary.** All compiled Python module bodies now seed a minimal `__spec__` in
`load_into`. The package discriminator is inverted: a package gets
`submodule_search_locations = None` while a plain module gets an empty list — the
opposite of CPython. `exec_found` then calls `attach_module_spec` for packages,
but its `__spec__.is_some()` early return means the minimal spec is never enriched
with `loader`/`get_resource_reader` or the real search locations. Resource readers
for disk packages lose the richer spec the comment promises post-exec.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/importer.rs:791-798` — `submodule_search_locations` set to
  `None` for packages, empty `PyList` for plain modules (inverted).
- `crates/ap-run/src/importer.rs:1573-1575` — `attach_module_spec` early-returns
  when `__spec__` already present, so enrichment never runs.
- `crates/ap-run/src/importer.rs:1570-1642` — `attach_module_spec` (the enrichment body).
- `crates/ap-run/src/importer.rs:764-765` — comment promising post-exec enrichment.

**Trigger.**
```python
import email
print(email.__spec__.submodule_search_locations)   # CPython: a non-None list
import colorsys
print(colorsys.__spec__.submodule_search_locations) # CPython: None
```
Plus: `importlib.resources.files(pkg)` should reach the native package directory
reader, not the readerless compatibility fallback.

**Evidence.** `load_into` seeds `__spec__` with `submodule_search_locations` set
inverted at :791-798. `attach_module_spec` starts with
`if ns.get_str("__spec__").is_some() { return; }` (:1573-1575), so the minimal
spec is left un-enriched; the `loader`/`get_resource_reader` wiring at
:1588-1621 is therefore unreachable on this path. No live probe was run at HEAD
(report reference-only: CPython reports a non-None locations list for `email`,
None for `colorsys`).

**Provenance.** `f29dae1a4` (2026-11-23) introduced unconditional pre-exec spec
creation; `8ae9d62f8` (2026-11-24) introduced the reversed locations values.
Related to, but distinct from, GH #77 (exec namespace) and prior I9
(namespace-package metadata).

**Suggested fix.** Seed the complete, correct spec before execution (packages:
list with the real package dir; nonpackages: `None`), or enrich the same spec
object after execution without replacing it. Add a package/module
`submodule_search_locations` differential plus an `importlib.resources.files` test.

**Revisit conditions.** Re-check if `attach_module_spec` stops early-returning on a
pre-seeded `__spec__`.

---

## Issue 6 — ImportError `.msg` is thread-global, not exception-owned

**Title:** `ImportError.msg is thread-global, not exception-owned`

**Summary.** Importer raises overwrite a thread-local `LAST_IMPORT_MSG`.
`exception_attr` receives only `(class, name)` — not the exception object — and
returns that TLS cell for every `ImportError`/`ModuleNotFoundError`. Consequently a
previously caught exception's `.msg` changes after an unrelated later import
failure, and a directly constructed `ImportError('first')` receives the last
importer's text (or empty string) instead of its own message.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/importer.rs:55-58` — `raise()` writes `LAST_IMPORT_MSG`.
- `crates/ap-run/src/importer.rs:75-79` — `raise_mnf()` writes it too.
- `crates/ap-run/src/importer.rs:70-71` — the TLS declaration.
- Reader: `crates/ap-run/src/builtins_modules.rs:20598-20616` — `exception_attr(class, name)`; `"msg"` → `last_import_msg().unwrap_or_default()`.
- Call site: `crates/ap-run/src/interp.rs:17073` — `exception_attr(&o.name, name)` (no receiver object).

**Trigger.**
```python
try: import no_such_module_a
except ImportError as e1: first = e1
try: import no_such_module_b
except ImportError: pass
print(first.msg)              # changes to the SECOND message
e = ImportError('first'); print(e.msg)   # empty or last importer text
```

**Evidence.** `exception_attr` takes only `(class, name)` and returns
`crate::importer::last_import_msg().unwrap_or_default()` for `"msg"`
(builtins_modules.rs:20614-20616). The reader passes only `&o.name` (a string), so
there is no per-instance payload (interp.rs:17073). No live probe was run at HEAD
(report reference-only: `ImportError('first')` and `ImportError('second')` retained
distinct `.msg` under CPython 3.14.7).

**Provenance.** `252e9fd5d` (2026-12-01, gh #94 module/class alias faces) added the
`.msg` face; the `.name` TLS design predates this window. Distinct from GH #94
(typing `_BaseGenericAlias` rejects `__module__`).

**Suggested fix.** Store message/name/path on each exception (or derive `.msg`
from the instance's own constructor/raise payload) and pass the receiver into the
attribute reader. Add a regression with two simultaneously live exceptions plus a
directly constructed `ImportError('x')`.

**Revisit conditions.** Re-check if ImportError instances gain a materialized attrs
bag that `exception_attr` consults before the TLS fallback.

---

## Issue 7 — print(file=...) rejects surrogate sep/end even for text writers like StringIO

**Title:** `print(file=StringIO) rejects surrogate sep/end unconditionally`

**Summary.** In `print_to_file`, the separator and end surrogate checks are
unconditional and return a `UnicodeEncodeError` regardless of stream kind; only
the flush is gated by `is_stdout`/`is_stderr`. The argument check two lines later
is correctly gated on console kind. So a text-only writer such as `io.StringIO`,
which accepts surrogate strings, never receives a surrogate separator or ending.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/builtins.rs:492-499` — surrogate `sep` returns `print_encode_error` unconditionally.
- `crates/ap-run/src/builtins.rs:536-543` — surrogate `end` returns `print_encode_error` unconditionally.
- `crates/ap-run/src/builtins.rs:504-518` — the surrogate **argument** check, correctly gated on `is_stdout || is_stderr`.
- Dispatch: `crates/ap-run/src/builtins.rs:338-340` (`file=` → `print_to_file`).

**Trigger.**
```python
import io
buf = io.StringIO()
print('a', 'b', sep='\ud800', end='\udfff', file=buf)
# CPython StringIO stores 'a\ud800b\udfff'; given source: raises UnicodeEncodeError
```

**Evidence.** At builtins.rs:492 the `if has_surrogates_bytes(sep)` branch returns
`Err(print_encode_error(sep))` without consulting `is_stdout`/`is_stderr`; the same
applies to `end` at :536. Contrast the argument branch at :504, guarded by
`(is_stdout || is_stderr)`. No live probe was run at HEAD (report reference-only:
CPython StringIO stored the surrogate string successfully).

**Provenance.** Introduced by `fdf6b75fe` (2026-11-29, B2/F1 consumer leaf B).
Related to the previously closed B2/F1/#48 consumer family. Coverage gap:
`bughunt_surrogate_repr.rs:491-492` prints a surrogate **argument** to StringIO
with `end=''`, missing surrogate sep/end.

**Suggested fix.** Apply console encoding checks only at console sinks; pass all
strings (including sep/end) to generic writers and let the writer choose its own
encoding policy. Add explicit `file=` and redirected `sys.stdout` tests with
surrogate arguments, separators, and endings.

**Revisit conditions.** Re-check if `print_to_file` is unified with the implicit
stdout path.

---

## Issue 8 — UTF-16 BOM error metadata combines absolute offsets with a truncated `.object`

**Title:** `UTF-16 BOM decode: .object truncated while start/end are absolute`

**Summary.** On the `utf-16` BOM path the caller strips the BOM and passes
`body = &raw[2..]` plus `pos_base = 2`. The decoder adds the base to `start`/`end`
but passes only `body` to `decode_err`, which stores the shortened input as
`.object`. The result is a span outside the object's length, so clients cannot
recover the offending bytes from the exception. CPython keeps the full original
bytes as `.object` with the same span.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/methods.rs:2774-2783` — BOM strip, `body=&b[2..]`, `base=2`, then `decode_utf16_off(body, sel, errors, le, base)`.
- `crates/ap-run/src/builtins_modules.rs:1806-1813` — parallel `_codecs` route, same strip/base.
- `crates/ap-run/src/surr_codec.rs:545-551` — `decode_utf16_off(..., pos_base)`; `b` is the stripped body.
- `crates/ap-run/src/surr_codec.rs:612-624` — lone-high-surrogate strict error: span `i+pos_base .. end+pos_base`, object passed as the body.
- `crates/ap-run/src/surr_codec.rs:174-191` — `decode_err`: `.object = orig` (whatever slice it was given).

**Trigger.**
```python
try: b'\xff\xfe\x00\xd8'.decode('utf-16')
except UnicodeDecodeError as e:
    print(e.object, e.start, e.end, e.object[e.start:e.end])
```
Source predicts `.object == b'\x00\xd8'`, span `(2,4)` — out of range for that
object. CPython: `.object == b'\xff\xfe\x00\xd8'`, span `(2,4)`.

**Evidence.** `decode_utf16_off` receives the BOM-stripped `b` and a `pos_base`;
`decode_err` stores its `orig` argument verbatim as `.object`, while the span adds
`pos_base`. No branch re-attaches the stripped BOM bytes to `.object`. No live
probe was run at HEAD (report reference-only: CPython carried the full four-byte
object and span `(2,4)`).

**Provenance.** `005d9990b` (2026-11-30) added structured exception payloads to the
preexisting BOM-offset decoder, exposing the mismatch; BOM stripping/base offsets
came from `f0c629d04`. Residual of the UnicodeError payload family (GH #60,
now closed) — this BOM-specific mismatch is a remaining gap, not the same defect.
`bughunt_surrogate_repr.rs:712` tests UTF-16 truncation without a BOM.

**Suggested fix.** Pass the full original bytes plus a body offset and always
construct `.object` from the original input while scanning the body. Pin
`.object`/`.start`/`.end` together for both endiannesses and UTF-32 BOM handling.

**Revisit conditions.** Re-check whenever the BOM-stripping callers or `decode_err`
signature change.

---

## Issue 9 — Embedded import classification is always-true (`looks_like_package_init`)

**Title:** `Embedded import: looks_like_package_init returns constant true`

**Summary.** `looks_like_package_init` ignores its bytes argument and returns
`true`; `exec_found` uses it to treat every embedded store key as a package face.
The package/flat-module label therefore depends only on the caller passing the
matching name, and any embedded key reached through the package arm gets a
`__path__` label. If the embedded generator ever emits a bare key for a non-init
file, or an embedded name is resolved without its exact key match, this mislabels
a flat module as a package.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/importer.rs:722-728` — `fn looks_like_package_init(_bytes: &[u8]) -> bool { true }`.
- `crates/ap-run/src/importer.rs:1711-1717` — `exec_found` `Found::Embedded` arm:
  `is_package = source_for(emb_name).map(looks_like_package_init).unwrap_or(false)`.

**Trigger.** Reachable when a compiled Python module body is embedded under a
bare (non-`__init__`) key, or any embedded lookup resolves a non-package name
through the package arm. No concrete false label was proven in this pass; the
defect is the constant classification itself.

**Evidence.** `looks_like_package_init` unconditionally returns `true`
(importer.rs:727) and `exec_found` folds it into `is_package` (:1711-1713), then
routes `is_package && *emb_name == name` into the package branch (:1714-1719).
No live probe was run; the symptom was not separated from prior embedded-store
defects in the report.

**Provenance.** Recorded in the audit's "Additional observations" (not promoted to
a standalone finding). Overlaps prior I3/I8/I11 embedded-store reports; promoted
here as its own source-confirmed item.

**Suggested fix.** Decide the flag from the key/label (the generator already knows
which keys are `__init__` files) rather than a constant; or restore a real
bytes-based detection. Add an embedded flat-module test asserting no `__path__`
is attached.

**Revisit conditions.** Re-check if the embedded generator's key scheme changes or
if per-file policy is implemented.

---

## Issue 10 — SourceFileLoader.get_code/source_to_code/path_stats silently return None

**Title:** `SourceFileLoader get_code/source_to_code/path_stats return None`

**Summary.** `get_code`, `source_to_code`, and `path_stats` are explicit v0 stubs
that return `None` with a comment rather than a loud refusal or a real
implementation. `None` is a fail-open result callers may treat as "no code / no
stats", masking an unsupported surface.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/builtins_modules.rs:24854` — `"path_stats" => Ok(Value::None)`.
- `crates/ap-run/src/builtins_modules.rs:24857` — `"get_code" | "source_to_code" => Ok(Value::None)`.
- Design note: `crates/ap-run/src/builtins_modules.rs:24757-24758`.

**Trigger.** Call `SourceFileLoader.get_code(fullname)`, `source_to_code(data,
path)`, or `path_stats(path)` and observe `None` instead of a code object /
stat tuple / loud error.

**Evidence.** The dispatch arms return `Value::None` with v0 comments
(builtins_modules.rs:24854, :24857). No live probe was run.

**Provenance.** Recorded in the audit's "Additional observations"; v0 loader
surface introduced with the importlib loader work (`a54a9969a`, 2026-11-23).

**Suggested fix.** Implement `path_stats` (stat tuple) and `source_to_code`
(compile to a code object); if `get_code` cannot be supported, raise a clear
`NotImplementedError`/`ImportError` instead of returning `None`.

**Revisit conditions.** Re-check if the loader is completed or if a real code-object
compiler surface becomes available.

---

## Issue 11 — SuperStackGuard cannot restore a caller entry popped below the saved depth

**Title:** `SuperStackGuard truncate-only cannot restore an under-popped caller`

**Summary.** `SuperStackGuard` snapshots only the super-stack length and restores
via `truncate(saved)`. `truncate` can only remove entries; it cannot reinstate a
caller entry that an imported module's body popped below the saved depth. M16
replaced a per-entry deep clone with this length-only snapshot to cut cost on the
hot import path, so the guard now only fixes over-push, not under-pop.

**Exact site (file:line at 0df50997).**
- `crates/ap-run/src/importer.rs:908-924` — snapshot site: `saved_super_len = interp.super_stack.lock()...len()` and consruction of `SuperStackGuard`.
- `crates/ap-run/src/importer.rs:991-1004` — `impl Drop for SuperStackGuard`: `if st.len() != self.saved { st.truncate(self.saved); }`.

**Trigger.** Any import executed with an enclosing `super()` context staged where
the imported body under-pops the shared `super_stack` (e.g. an early return /
generator sink). The enclosing method then sees a stack too short — the exact T2
symptom this guard was added for — without restoration.

**Evidence.** `SuperStackGuard` stores only `saved: usize` and applies
`st.truncate(self.saved)` (importer.rs:999-1001); `truncate` never grows the stack.
No concrete still-live imbalanced-pop producer was proven in this pass; recorded as
an unverified invariant risk. No live probe was run.

**Provenance.** M16 (memperf M1) change documented in the comment at
importer.rs:908-915; originally introduced with the T2 pytest
`PytestPluginManager.__init__` fix. Overlaps prior T2 residuals note (imbalanced
super_stack on nested imports).

**Suggested fix.** Snapshot the caller's own entries (not just the length) or record
the boundary entries so an under-pop can be repaired; alternatively make
push/pop balanced by construction (e.g. scoped push with RAII). Add a regression
that under-pops inside an imported body and asserts the caller's context survives.

**Revisit conditions.** Re-check if a concrete imbalanced-pop producer is
reproduced, or if `super_stack` push/pop is made balanced.
