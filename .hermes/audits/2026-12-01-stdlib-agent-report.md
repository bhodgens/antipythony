# Stdlib / builtins / methods / importer bughunt

## Scope and evidence discipline

- Audit and re-verification pin: `fc9ca57104c2b06e5b30889f2b06a983a999b37e`.
- Base: `7a6d1365a9008c5d4cb027ab022a93175d7c7cc2`; requested Nov 17–Dec 1 window.
- Read-only worktree: `/Users/caimlas/.git/worktrees/bughunt-20261201-two-weeks/stdlib`. Initial and final `git status --short` were empty; final HEAD remained the audit pin.
- **No cargo/build/test or antipythony execution was performed. For every product finding below, no live probe was run.** These are source-supported findings, not reproduced runtime verdicts. Severity is the expected impact if the traced path is exercised.
- Small reference-only commands ran `/opt/homebrew/bin/python3.14 -B -c ...`, reporting **CPython 3.14.7**, to verify decoder semantics, StringIO behavior, exception message identity, and SourceFileLoader namespace/spec identity. The loader reference used the existing `vendored_stdlib/colorsys.py`; no fixture files were created.
- Prior-status means deduplication against the supplied `prior-reports/`, not a claim to have searched every GitHub issue.

## Ranked findings

### STDLIB-1 — HIGH — Mutex conversion makes successful `Element.findtext` self-deadlock

**Sites:** `crates/ap-run/src/lxml.rs:2793`, `:2797–2802`.

**Trigger:**
```python
from lxml import etree
r = etree.fromstring('<r><a>value</a></r>')
print(r.findtext('a'))
```

**Evidence and live route:** `elem_attr` exposes `findtext` in both element method lists (`lxml.rs:2586,2612`) and binds `__ap_lxml__.findtext` (`:2625–2630`). `builtins_modules.rs:20225–20226` dispatches that marker to `call_elem`. The `match` scrutinee at `lxml.rs:2793` borrows a temporary `MutexGuard` from `doc.lock()`. That temporary lives through the match expression. On a nonempty node result, the `findtext` arm locks the same non-reentrant document mutex again at `:2799`. The old `RefCell` allowed the nested immutable borrows; replacing both borrows with exclusive locks changes that behavior. A missing-node probe does not exercise the second lock.

**Introducing change:** `ed8564e1a` (2026-11-28), `fix(unsafe-soundness2): compiler-proven Send/Sync for the audit's weak-type list`.

**Fix direction:** Evaluate XPath inside an explicit inner scope and drop its guard before the match; then acquire a new guard for string extraction, or retain one explicit guard and reuse it without re-locking.

**Prior status / coverage:** NEW in supplied reports. `crates/ap-run/tests/lxml_differential.rs:171–178` tests `find`/`findall`, not `findtext`; a complete text search of that test file found no `findtext(`. Add a bounded nonempty-match regression. No live probe was run; the predicted hang was not experimentally measured.

### STDLIB-2 — HIGH — New UTF-8 decoder rejects valid U+D000–U+D7FF text

**Sites:** `crates/ap-run/src/surr_codec.rs:379–394`, `:429–441`.

**Trigger:** `b'\xed\x80\x80'.decode('utf-8')`, or a UTF-8 round trip of `chr(0xd000)`.

**Evidence and live route:** `methods.rs:2762–2765` routes ordinary `bytes.decode('utf-8', errors)` to `decode_utf8`. The decoder unconditionally sets `cp_opt=None` for **every** `0xED` lead at `surr_codec.rs:388–393`. Only ED **A0–BF** is surrogate territory; ED **80–9F** encodes ordinary valid scalars. Its later surrogatepass special case also only admits A0–BF, so no branch restores valid ED80–ED9F input. Strict decoding raises; replace emits replacement characters; ignore drops valid text. `_codecs.utf_8_decode` also reaches this engine at `builtins_modules.rs:1477`, although its explicit `final=False` valid-input fast path can mask this bug.

**Reference-only result:** CPython decoded both `ed8080` and `ed9fbf` to `\ud000` and `\ud7ff`, respectively, under all of strict/replace/ignore/surrogatepass.

**Introducing change:** `f0c629d04` (2026-11-20), `V016 (3/4): ap-run surrogate-aware codec engine + WTF-8 runtime fixes`. The erroneous comment explicitly generalizes a surrogate-only probe to every ED lead.

**Fix direction:** Validate the decoded scalar and ED second-byte bounds, not the lead byte alone. Add boundary round trips D000, D7FF, D800 and E000 through bytes.decode and codecs.decode.

**Prior status / coverage:** NEW in supplied reports; distinct from known B2/F1 unsafe carrier and B7 exception fields. `bughunt_surrogate_repr.rs:90–115` and `V048-surrogate-strings.py:39–47` exercise ED A0 surrogate forms, not the valid ED 80–9F range. No live probe was run.

### STDLIB-3 — MEDIUM — Decoder error handlers silently replace errors they must reject

**Sites:** `surr_codec.rs:514–518`, `:582–587`, `:629–639`, `:669–679`, `:712–725`, `:769–782`.

**Triggers and source-predicted behavior:**

| Expression | Source predicts | CPython 3.14.7 reference observed |
|---|---|---|
| `b'\xff'.decode('utf-8','surrogatepass')` | U+FFFD success | UnicodeDecodeError |
| `b'\x00'.decode('utf-16-le','surrogatepass')` | U+FFFD success | UnicodeDecodeError: truncated data |
| `b'\x00\xd8'.decode('utf-16-le','surrogateescape')` | U+DC00 + U+DCD8 success | UnicodeDecodeError |
| `b'\x00\xd8'.decode('utf-16-le','xmlcharrefreplace')` | U+FFFD success | TypeError: don't know how to handle UnicodeDecodeError in error callback |
| `b'\x00\x00\x11\x00'.decode('utf-32-le','surrogatepass')` | U+FFFD success | UnicodeDecodeError: code point not in range(0x110000) |

**Evidence and live route:** The methods decode dispatcher at `methods.rs:2762–2810` reaches these UTF engines. `handler_known` accepts encode-only callbacks as known names (`surr_codec.rs:64–75`), after which UTF-16/32 fallback arms turn them into replacement characters. The surrogateescape loops map every byte, including ASCII 00, to DC00+byte; CPython only rescues bytes 80–FF and raises when an unrescuable ASCII byte occurs. UTF-8's explicit surrogatepass invalid-byte arm knowingly replaces instead of raising.

**Introducing change:** `f0c629d04` (2026-11-20); `1c54a8718` subsequently changed carriers without correcting handler decisions.

**Fix direction:** Implement each handler's error-type/range contract; surrogatepass may preserve correctly encoded surrogate units, not arbitrary malformed input. Reject encode-only callbacks on decoding. Test malformed input crossed with each supported handler, not just successful surrogate round trips.

**Prior status / coverage:** NEW specific cases in supplied reports, related to the broader codec conformance campaign. Inspected surrogate tests cover valid surrogatepass round trips; `V048:47` explicitly skips a truncated surrogatepass form. No live probe was run.

### STDLIB-4 — MEDIUM — `SourceFileLoader.exec_module` replaces the module namespace instead of executing into it

**Sites:** `crates/ap-run/src/importer.rs:755`, `:1921–1924`, `:1930–1932`; public caller `builtins_modules.rs:24801–24825`.

**Trigger:** Create a module from a loader spec, set `m.seed=42`, save `old_dict=m.__dict__`, then `loader.exec_module(m)`. A source body `answer=seed+1` should see 42. Reexecuting a previously populated module should preserve names the new body does not overwrite.

**Evidence:** `exec_module_file` calls `load_into`, which unconditionally allocates `PyDict::new()` at `:755`; before execution it swaps that fresh dict into `m.module_ns`. Existing globals disappear, old `__dict__` aliases stop tracking the module, preexisting function globals still reference the detached old dictionary, and the caller's `__spec__` is replaced by the minimal newly minted spec. There is no merge or reuse of the supplied module namespace.

**Reference-only result:** A SourceFileLoader execution of the existing colorsys source returned `old_dict is m.__dict__ == True`, `m.seed == 42`, `m.__spec__ is spec == True`, and populated `rgb_to_hsv` into `old_dict`.

**Introducing change:** `a54a9969a` (2026-11-23), real importlib loader surfaces.

**Fix direction:** Pass the target module dictionary into loading/frame/registry setup; preserve existing globals and caller metadata. Test module dict and old function globals identity before and after reexecution, plus a body that consumes a preseeded global.

**Prior status / coverage:** NEW in supplied reports; not I7's separate `importlib.reload` no-op. Existing direct exec_module uses found in `tests/ce-s1/*_driver.py` exercise fresh module loading, not a prepopulated namespace. No live probe was run.

### STDLIB-5 — MEDIUM — Pre-exec `ModuleSpec` has package polarity reversed and blocks later enrichment

**Sites:** `crates/ap-run/src/importer.rs:785–800`, `:1571–1575`, `:1588–1621`.

**Trigger:** Import an ordinary disk package and inspect `pkg.__spec__.submodule_search_locations`; inspect the same attribute on an ordinary `.py` module. Resource readers for disk packages also lose the richer spec previously attached after execution.

**Evidence and live route:** All compiled Python module bodies enter `load_into`, which now seeds `__spec__`. At `:793–796`, a package receives `None`, while a plain module receives an empty list: the opposite of the Python package discriminator. `exec_found` calls `attach_module_spec` for packages, but its `__spec__.is_some()` early return means the newly created minimal spec is never enriched with `loader/get_resource_reader` or correct search locations. The comment at `:764–765` promising post-exec enrichment contradicts that branch. Vendored resources consumes the spec through `_common.py:129–131`; `_adapters.py:145–154` suppresses the missing loader attribute and falls back to a readerless compatibility path rather than the native package directory reader.

**Reference-only result:** CPython reports a non-None locations list for `email` and None for ordinary `colorsys`.

**Introducing changes:** `f29dae1a4` (2026-11-23) introduced unconditional pre-exec spec creation; `8ae9d62f8` (2026-11-24) introduced the reversed locations values.

**Fix direction:** Seed the complete correct spec before execution, or enrich the same spec object after execution without replacing it. Package locations must contain the actual package directory; nonpackages must use None.

**Prior status / coverage:** NEW disk-package regression in supplied reports; related but not identical to prior I9 (namespace-package metadata). `import_differential.rs`'s inspected package test checks imports/values, not these spec fields. No live probe was run.

### STDLIB-6 — MEDIUM — ImportError `.msg` is thread-global, not exception-owned

**Sites:** `crates/ap-run/src/importer.rs:50–58,67–83`; `builtins_modules.rs:20637–20640`; reader `interp.rs:17015–17051`.

**Trigger:** Save one caught ModuleNotFoundError, cause a second missing-module import, then read the first exception's `.msg`. Alternatively construct `ImportError('first')` directly and inspect `.msg` without any importer failure.

**Evidence:** Importer raises overwrite `LAST_IMPORT_MSG`. `exception_attr` receives only `(class,name)`, not an exception object, and returns that TLS cell for every ImportError/ModuleNotFoundError. The interpreter consults that helper for exception attribute reads. Consequently an earlier exception's message changes after an unrelated later import failure, and a directly constructed exception receives the last importer's text or an empty string instead of its own message.

**Reference-only result:** Constructed `ImportError('first')` and `ImportError('second')` retained distinct `.msg` values `first second`.

**Introducing change:** `252e9fd5d` (2026-12-01), gh #94 module/class alias faces. Existing `.name` TLS design predates this window; this finding is about the newly added `.msg` face.

**Fix direction:** Store message/name/path on each exception or derive `.msg` from its own constructor/raise payload, and pass the receiver into any helper. Add two simultaneously live exceptions plus a direct constructor regression.

**Prior status / coverage:** NEW in supplied reports. Inspected import-error tests compare raise text, not the stability of two retained exception objects. No live probe was run.

### STDLIB-7 — MEDIUM — Explicit `print(file=...)` rejects surrogate separators/end even for StringIO

**Sites:** `crates/ap-run/src/builtins.rs:338–340`, `:480–487`, `:524–531`.

**Trigger:**
```python
import io
buf = io.StringIO()
print('a', 'b', sep='\ud800', end='\udfff', file=buf)
```

**Evidence and live route:** Explicit file= dispatches to `print_to_file`. Its separator and end checks are unconditional: a surrogate enters the error branch regardless of `is_stdout/is_stderr`. Only flushing the prefix is gated by stream kind. Contrast the argument check at `:492`, which correctly gates rejection on console stream kind. Thus text-only writers accepting surrogate strings never receive the payload. Redirected implicit sys.stdout uses a different path and does not have this unconditional restriction.

**Reference-only result:** CPython StringIO stored `'a\ud800b\udfff'` successfully.

**Introducing change:** `fdf6b75fe` (2026-11-29), B2/F1 consumer leaf B.

**Fix direction:** Apply console encoding checks only at console sinks; pass all strings, including sep/end, to generic writers and let the writer select its own encoding policy. Add both explicit file= and redirected sys.stdout tests with surrogate arguments, separators, and endings.

**Prior status / coverage:** NEW specific regression in supplied reports, in the previously closed B2/F1/#48 consumer family. `bughunt_surrogate_repr.rs:491–492` prints a surrogate **argument** to StringIO with `end=''`, missing surrogate sep/end. No live probe was run.

### STDLIB-8 — MEDIUM — UTF-16 BOM error metadata combines absolute offsets with a truncated `.object`

**Sites:** `crates/ap-run/src/methods.rs:2774–2783`; `surr_codec.rs:545–550`, `:612–623`, `:174–189`; parallel `_codecs` route `builtins_modules.rs:1806–1814`.

**Trigger:** Catch the error from `b'\xff\xfe\x00\xd8'.decode('utf-16')` and inspect `(e.object,e.start,e.end,e.object[e.start:e.end])`.

**Evidence:** The caller strips the BOM and passes `body=&b[2..]` plus `pos_base=2`. The decoder adds the base to start/end but passes only `body` to `decode_err`, which stores that shortened input as `.object`. For this trigger source predicts `.object == b'\x00\xd8'` and span `(2,4)`, outside that object's length. This is not merely error-message wording: clients cannot recover offending bytes using the exception span.

**Reference-only result:** CPython carries the original four-byte object `b'\xff\xfe\x00\xd8'` and span `(2,4)`.

**Introducing change:** `005d9990b` (2026-11-30) added structured exception payloads to the preexisting BOM-offset decoder and exposed the mismatch. BOM stripping/base offsets were added by `f0c629d04`.

**Fix direction:** Pass the full original bytes plus a body offset, and always construct `.object` from the original input while scanning the body. Pin `.object`/`.start`/`.end` together for both endiannesses and UTF-32 BOM handling.

**Prior status / coverage:** KNOWN FAMILY, newly identified residual: prior B7 and #60 addressed UnicodeError payload completeness; this BOM-specific mismatch was not found in supplied reports. `bughunt_surrogate_repr.rs:712` tests UTF-16 truncation without a BOM. No live probe was run.

## Additional observations not promoted to independent findings

- Embedded import classification remains suspicious: `looks_like_package_init` returns constant true (`importer.rs:722–728`), and `exec_found` uses it to treat every embedded key as a package (`:1708–1717`). Supplied prior I3/I8/I11 already cover serious embedded-store defects. Did not spend a standalone-binary lane on separating this symptom from those prior reports; do not count this as a new reproduced finding.
- `SourceFileLoader.get_code/source_to_code` return `None` and `path_stats` returns `None` (`builtins_modules.rs:24879–24882`) by explicit v0 comments. This is a fail-open unsupported surface worth replacing with a loud refusal or real implementation; not counted separately from the loader work above.
- `SuperStackGuard` now saves only a length and calls `truncate`, so it cannot restore a caller entry popped below the saved depth (`importer.rs:908–923,989–1003`). No concrete still-live imbalanced-pop producer was proven in this pass; recorded as an unverified invariant risk, not a bug.
- Existing `print` redirected-writer error swallowing and dict method error swallowing were visible but already existed before this base; not mislabeled as new regressions.

## Actual coverage and limitations

**Deeply traced:** importer diff and its namespace/spec lifecycle; lxml RefCell-to-Mutex diff and bound-method dispatch; new surrogate-aware UTF decoders and live method/_codecs callers; print's explicit-vs-implicit stream split; ImportError attribute producer/consumer; selected methods changes including join fast path, slice assignment, alias substitution, and dict views.

**Sampled/read, not exhaustively audited:** `builtins.rs` changed-hunk inventory and selected bodies; the very large `builtins_modules.rs` diff (codec/importlib/exception/hashlib/random excerpts); `mbc.rs` carrier/error-construction/HZ changes; `mbc_utf7.rs` change inventory; changed vendored diffs for annotationlib, inspect, typing, ctypes, bz2/lzma, _posixsubprocess, urllib.request. New fractions/getopt/timeit/zoneinfo implementations and generated multibyte tables were inventoried, not exhaustively reviewed. No claim of whole-file or all-window semantic coverage.

**Prior reports consulted:** targeted searches across the supplied report set, with detailed reads of the Nov 26 importer table, surrogate representation design, surrogate closeout references, codec B7 entries, and Dec 1 weekly audit references. Prior known issues were not assumed fixed solely from closeout text.

**Tests:** source inspection only of relevant differential/corpus files. No suite was executed and no pass/fail count is claimed. The next validation step is a separately authorized bounded product probe for these exact triggers, especially the lxml hang, while respecting the host's single-heavy-lane rule.

**Tool issue:** one `search_files` content search returned `Operation not permitted`; retried via scoped Python reads of the supplied prior-report files. No repository edits, installations, credentials access, or commits. Only this report was written.
