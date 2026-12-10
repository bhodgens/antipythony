# Idle-capacity stdlib surface sweep — wave 2 — 2026-12-09

Follow-up to `stdlib-sweep-2026-12-09.md` (wave 1, gh #269–#327): byte-exact
`dir()`-surface + behavioral differential of the vendored stdlib in the
antipythony release binary against the live CPython 3.14.7 oracle, for every
common module wave 1 did NOT cover.

- **Binary**: `/Users/caimlas/git/antipythony/.worktrees/main-land/target-r20/release/antipythony`
  sha256 `9577414cfc81d0849cc03a22932ed220b077b4216449bc2447420d4a70c55790`
  (mtime 2026-12-09 12:44 MST). No cargo, no source edits — audit + issues only.
- **Oracle**: python3.14 = CPython 3.14.7, macOS aarch64.
- **Method**: `import m; {n: type(getattr(m, n)).__name__ for n in dir(m)}` serialized
  JSON from both runtimes (name sets + kinds), diffed byte-exactly with the same
  noise classes as wave 1 (`__doc__`/`__file__`/`__loader__`/`__spec__` etc. → #327);
  plus behavioral one-liners (stdout + exception compare) and hang probes with
  `timeout 8–20`. Probes/harness in `/Volumes/tmp/wt-sweep2/.scratch/`
  (`harness2.py`, `results_sweep2.jsonl`, `behavior1–12.py`).
- **Modules audited**: 150 probe targets = 108 real modules (incl. submodule faces)
  + 42 negative-control names (all correctly ModuleNotFoundError under both
  runtimes, dropped from scoring). No wave-2 module import hung; the one hang
  found is a builtin-level repro (below), not an import.

## Result

- **42 module faces CLEAN** (byte-identical surface modulo #327 noise):
  `__main__`, `_osx_support`, `_weakrefset`, argparse, concurrent, email,
  email._policybase, email.charset, email.encoders, email.errors, email.generator,
  email.header, email.headerregistry, email.iterators, email.mime, email.parser,
  email.quoprimime, email.utils, errno, html, html.entities, html.parser,
  http.cookiejar, http.server, importlib.readers, logging.config, logging.handlers,
  pydoc_data, pydoc_data.topics, unittest.util, urllib, urllib.error, urllib.parse,
  urllib.response, urllib.robotparser, xml, xml.dom, xml.dom.minidom,
  xml.dom.pulldom, xml.parsers, xml.sax, xmlrpc.server.
- **66 faces with gaps** → 17 module-cluster issues (#331–#347).

## Issues filed (per cluster)

| Cluster | Issue | Headline gaps |
|---|---|---|
| http + email import band | #331 | **email.policy + all email.mime.* unimportable** (`HeaderRegistry` lacks `__doc__` → MIMEText/modern parsing dead); http missing HTTPMethod/StrEnum + 3 status consts; http.cookies `SimpleCookie.load` KeyError; email.message leaks `walk` |
| xml cluster | #332 | **ElementTree/minidom parsing NotImplementedError (no pyexpat)**; expat 7 names missing; xml.sax.handlers absent; ET `_set_factories` missing |
| unittest/mock/logging | #333 | **MagicMock not callable** (`'MagicMixin' object is not callable`); **dictConfig KeyError ConvertingDict**; RotatingFileHandler.info missing; unittest missing IsolatedAsyncioTestCase; mock 4 kinds |
| sqlite3 | #334 | **200/207 names missing** (whole DB-API + ~160 SQLITE_* consts); DB use NotImplementedError (v0 shim) |
| dbm/shelve/marshal/wave | #335 | dbm (+dumb/gnu), shelve, wave all ModuleNotFoundError; marshal.loads refuses v0; marshal 4 builtin-kinds |
| absent module band | #336 | **~35 modules absent**: runpy, site, getpass, fileinput, code, trace, doctest, smtplib/imaplib/poplib/nntplib/telnetlib, cProfile/pstats/profile, tabnanny, symtable, turtle, this, antigravity, zipapp, modulefinder, graphlib, mailbox, tarfile, _compression, wsgiref band, pty/tty/termios/pipes, curses band, cmath, mmap, tracemalloc, ctypes.macholib band, asynchat/asyncore, _threading_local, _aix_support, _bootsubprocess |
| sys/builtins | #337 | sys 45 missing (stdlib_module_names, getsizeof, settrace/setprofile band, audit, _xoptions...); stdout/err/in not TextIOWrapper; implementation module-vs-SimpleNamespace; builtins missing __build_class__/breakpoint/exit/help/quit/PythonFinalizationError/UnicodeTranslateError + 7 leaked runtime names; ~50 kind drifts |
| socket/select/ssl | #338 | socket 182 missing (EAI_*/IPPROTO_*/IPV6_*/CMSG_*; AF_* plain int vs enum); select 30 missing — **kqueue kevent/KQ_* constants absent on macOS**; ssl 121 missing (ALERT_DESCRIPTION_*/SSL_ERROR_*/HAS_*/Purpose...) + leaked `create_urllib3_context` (urllib3-ism!) |
| posix/os.path band | #339 | **~95 os.py overlay names wrongly bound into posix** (environb, walk, makedirs, path, sep, getenv...); posix 12 missing; os.path 14 missing incl 3.14 `splitroot`; ~150 native fn kind drifts |
| _thread/threading | #340 | _thread 26 missing — **start_new_thread/start_joinable_thread absent (no raw thread spawn)**; threading 30 private names missing; RLock kind inverted both sides |
| urllib.request | #341 | **90 names missing; `urlopen` does not exist**; whole OpenerDirector/Handler band absent; ~25 leaked module bindings |
| pdb/zipimport/ftplib/secrets/gzip | #342 | pdb 65 missing + `do_help` gone (command dispatch stubbed); zipimport 40 missing (EOCD/zip64 consts + machinery); ftplib 20 missing; secrets missing SystemRandom/randbits; gzip 28 missing |
| importlib/concurrent.futures/codecs/encodings | #343 | **concurrent.futures: ThreadPoolExecutor/ProcessPoolExecutor/InterpreterPoolExecutor missing** (lazy-loader internals leaked); importlib faces 4+3+4 names; codecs 6 leaked internals + ~45 kinds; encodings 10 missing |
| ctypes | #344 | 71 missing incl **c_size_t/c_*int band** (restype-typed calls crash), Structure/Union/CFUNCTYPE kind inversions; ctypes.util 10 missing; macholib absent |
| bz2/lzma | #345 | small: 2+3 missing, Compressor/Decompressor classes are `function` vs `type`; roundtrips WORK |
| misc small faces | #346 | gc/time/marshal/atexit/faulthandler 100%-of-face function-vs-builtin kind drift; `_weakref` ReferenceType/ProxyType/CallableProxyType are plain **str** vs type; _ast leaks 15 names, missing TypeIgnore/type_param; pydoc/socketserver/subprocess/http.client/xmlrpc.client/email.feedparser kinds |
| **CRITICAL hangs** | #347 | **builtin `bytes(obj)` with `__bytes__` dunder HANGS the runtime** (rc=124, no traceback) — root cause of wave-1 uuid3/5 hang #322; **`"%x" % int` OverflowError on >64-bit ints** (breaks `str(UUID)`, `UUID.hex`; format()/hex() work) |

## Loudest behavioral divergences (all filed above)

1. `bytes(obj)` dunder dispatch hangs the runtime forever (#347) — also explains #322.
2. `email.policy`/`email.mime.*` cannot import at all — MIMEText + modern email parsing dead (#331).
3. `xml.etree.ElementTree.fromstring` / `minidom` — no pyexpat, XML parsing impossible (#332).
4. `sqlite3` = v0 shim: 200 names missing, any DB use NotImplementedError (#334).
5. `unittest.mock.MagicMock` not callable (#333).
6. `logging.config.dictConfig` crashes on first record (ConvertingDict KeyError) (#333).
7. `urllib.request.urlopen` missing (#341).
8. `concurrent.futures` executor trio missing (#343).
9. `_thread.start_new_thread` missing — no raw thread spawn (#340).
10. `"%x" %` on >64-bit ints OverflowError; CPython widens (#347).
11. `http.cookies.SimpleCookie.load` KeyError on any cookie string (#331).
12. `ctypes.c_size_t` absent → restype-typed foreign calls crash (#344).

## Behaviorally verified GREEN (probe evidence, behavior1–12.py)

html.parser (incl 500-deep nesting), gzip/bz2/lzma roundtrips, marshal.dumps
(loads refused), csv, base64, hashlib+hmac digests, json roundtrip, inspect.signature,
functools.lru_cache, string.Template, dataclasses, argparse, logging.basicConfig,
email.utils parsedate/parseaddr, unittest TestResult runs, subprocess.run,
threading spawn/join, secrets token_hex/compare_digest/choice, gc collect,
pydoc.render_doc, socket connect/getaddrinfo, ssl handshake surface, atexit band,
codecs.lookup, encodings import, zipimport dir-surface, pickle (non-buffer path),
zipfile (wave-1 #325 crash still present), os.path joins, time functions,
posix stat/strerror, faulthandler enable/disable, select poll, signal-free paths.

## Cross-cutting notes

- The `function` vs `builtin_function_or_method` kind drift remains systemic and
  now covers essentially every native face (gc, time, posix, codecs, atexit...).
  Counted under #327; only clusters where it distorts structure (Compressor
  classes being `function`, `RLock` inverting type↔function between modules) are
  called out per-issue.
- `ssl.create_urllib3_context` leak suggests a vendored patch originally written
  for scrapy's urllib3 pin is shipped in the stdlib face (#338).
- Probe artifacts: `/Volumes/tmp/wt-sweep2/.scratch/` (results_sweep2.jsonl =
  full raw diff for all 108 real modules; bodies/ = issue texts).
