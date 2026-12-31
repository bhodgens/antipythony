# PROBE-EXT — stdlib differential probe band (PyNum / textwrap / urllib.parse / zipfile+tarfile)

Lane: read-only probes, NO source changes. Binary: fresh release build from origin/main
**1d2c04d59** (`git rev-parse` verified; tip requirement met) at
`/Volumes/tmp/aptarget/probe-ext/release/antipythony` (shared probe-only target dir).
Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). All apx runs fenced via fence-run.sh with
APX_CE_* env scrubbed. Byte-exact stdout+stderr+rc comparison per case.

## FINAL SCOREBOARD: 79 cases | GREEN 62 | RED 18 | SKIP 0

| Band | Probe | Cases | GREEN | RED | Findings |
|---|---|---|---|---|---|
| PyNum | probe-ext/probe-pynum.py | 24 | 18 | 6 | .scratch/stdlib-pynum-findings.md |
| textwrap+str-width | probe-ext/probe-textwrap.py | 20 | 18 | 2 | .scratch/stdlib-textwrap-findings.md |
| urllib.parse | probe-ext/probe-urllib.py | 20 | 19 | 1 | .scratch/stdlib-urllib-findings.md |
| zipfile+tarfile | probe-ext/probe-ziptar.py | 16 | 7 | 9 | .scratch/stdlib-ziptar-findings.md |

## RED CAUSE SITES (named, first-hand read)

1. **zlib compressobj ignores wbits → silently corrupt raw-deflate streams**
   `crates/ap-run/src/builtins_modules.rs:25931` (`flate2::Compress::new(level, true)` —
   zlib_header hardcoded; args[1] method + args[2] wbits never parsed).
   Breaks: zipfile ZIP_DEFLATED write (zt02/zt03/zt05) — wheel-building would emit corrupt
   archives with rc=0. HIGHEST severity in this band.
2. **io ABCs are markers without IOBase method defaults → GzipFile.tell() AttributeError**
   `crates/ap-run/src/builtins.rs:3148-3187` (structural isinstance only);
   observed as `vendored_stdlib/gzip.py:280` ← `tarfile.py:1876`.
   Breaks: every tarfile gzopen/tar-open path (zt09/zt10/zt13/zt14/zt16).
3. **bz2/lzma file classes reject ctor args** `crates/ap-run/src/bz2_lzma.rs:81-83`
   (`install_plain_class`, no `__init__`); vendored shim bz2.py:17-36 never exec'd
   (bz2/lzma absent from augment list `importer.rs:1309-1381`).
   Breaks: tarfile w:bz2/w:xz (zt12), direct BZ2File/LZMAFile use.
4. **`globals().update()` in module-exec'd function doesn't reach module ns →
   re._constants stub → RegexFlag dead → decimal/fractions unimportable**
   - stub arm: `builtins_modules.rs:2376-2383` (MAGIC-only module);
   - opaque long-name flags: `builtins_modules.rs:2119-2147` (no `__or__`);
   - underlying exec-semantics bug first-hand repro: `exec(src, g)` where src calls
     `globals()['y']=2` then reads `y` → NameError (oracle: fine).
   Breaks: pn21/pn22 (decimal), pn23/pn24 (fractions).
5. **complex = Opaque pair, no numeric protocol** `builtins_modules.rs:43742`
   (`make_complex_value`) + `builtins.rs:2593-2604` (`builtin_abs` no complex arm).
   Breaks: pn19 (abs/complex type face/format).
6. **`_` grouping on decimal arms renders `,`** `crates/ap-run/src/format.rs:666-669` +
   `:683` (hardcoded `Some(',')`). Breaks: pn08 (`format(1234567,'_')` → `1,234,567`).
7. **str format-spec error precedence: '=' checked before sign** `format.rs:474-479` vs
   `:491-496` (CPython fires sign first when both present). Breaks: st08 (stderr text only).
8. **urllib unquote decode-site line drift** `vendored_stdlib/urllib/parse.py:710` vs
   upstream 714 — same exception type/message/rc, traceback frame line differs.
   Breaks: up08 (stderr attribution only).

Non-product: st09 rich import-skew (oracle has rich installed, apx doesn't) — recorded,
not counted as a stdlib bug. rich protocol probing SKIP per no-vendoring rule.

## Environment / discipline

- Build: `git fetch origin` first; HEAD = origin/main = 1d2c04d59; cold release build into
  /Volumes/tmp/aptarget/probe-ext (shared, probe-only).
- Every apx run: fence-run.sh (RSS 8GB cap, 3600s wall), APX_CE_* scrubbed.
- No product source changed; no GitHub issues filed (orchestrator files).
- Probe case files land in .scratch/probe-ext/ (zt tmp dirs under .scratch/probe-ext/tmp-*).
