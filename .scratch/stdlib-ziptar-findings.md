# stdlib-ziptar findings — zipfile+tarfile band (pip-adjacent), oracle 3.14.7 vs antipythony

Probe: `.scratch/probe-ext/probe-ziptar.py` (16 cases, per-case tmp dirs). **GREEN 7 / RED 9.**

## GREEN (7)

zt01 namelist/infolist/read + date_time sanity; zt04 BadZipFile on garbage magic; zt06
extractall → read-back; zt07 ZipInfo attrs (compress_size, is_dir, create_system); zt08
dir entries (`d/` is_dir detection); zt11 TarInfo defaults + tobuf head; zt15 pip/whl-style
layout (pkg/__init__.py + dist-info/METADATA, append, read-back).

## RED (9) — 3 distinct causes

### RED cluster A — zlib compressobj ignores wbits → corrupt raw-deflate output (zt02, zt03, zt05)

- zt02: ZIP_DEFLATED write→read roundtrip fails: `zlib.error: Error -3 while decompressing
  data: invalid stored block lengths` (`vendored_stdlib/zipfile/__init__.py:1195` in
  `ZipExtFile._read1`). ZIP_STORED roundtrips fine.
- Cross-check (first-hand): apx READS oracle-written deflated zips correctly (True);
  ORACLE CANNOT READ apx-written deflated zips. The DEFLATE **writer** is broken.
- Minimal repro: `zlib.compressobj(6, zlib.DEFLATED, 15)` and
  `zlib.compressobj(6, zlib.DEFLATED, -15)` produce BYTE-IDENTICAL output in apx — both
  start `0x78` (zlib header), len 35. Raw-deflate mode (wbits=-15, what zipfile uses) is
  never entered; the stream carries a zlib 2-byte header the raw reader misparses as a
  stored block header → `-3 invalid stored block lengths`.
- Cause site: `crates/ap-run/src/builtins_modules.rs:25931` —
  `ZCmpState { cmp: flate2::Compress::new(level, true), ... }`: the `zlib_header` flag is
  hardcoded `true`; the `compressobj(level[, method[, wbits]])` wbits argument (args[2]) and
  method (args[1]) are never read (only args[0] level, at 25906-25917). Fix shape: parse
  wbits like the decompressobj arm does (25864-25872) and pass
  `zlib_header = wbits >= -1` (flate2 `Compress::new(level, zlib_header)`).
- zt03: duplicate `writestr('m.txt', ...)` — oracle warns `UserWarning: Duplicate name` and
  `read('m.txt')` returns the SECOND payload (`b'def'`); apx crashes with the -3 decompress
  error while reading (case writes ZIP_DEFLATED). Same root as zt02; the duplicate-name
  semantics themselves were not separately observable until the writer is fixed.
- zt05: `testzip()`/CRC verify — same -3 crash (`zipfile/__init__.py:1671` → read path).

### RED cluster B — tarfile open path dies in gzip.GzipFile.tell() (zt09, zt10, zt13, zt14, zt16)

- Every tarfile case that OPENS a tar through the file object dies:
  `AttributeError: 'object' object has no attribute 'tell'` at
  `vendored_stdlib/tarfile.py:1876` (`self.offset = self.fileobj.tell()`) ←
  `vendored_stdlib/gzip.py:280` (`GzipFile.tell` → `super().tell()`).
  zt10/zt12 even hit it on the WRITE path (`tarfile.open('x', 'w:gz')` — TarFile.__init__
  tells the just-created GzipFile).
- Root (first-hand): `io.BufferedIOBase` in apx is a marker class with NO IOBase method
  surface — `hasattr(io.BufferedIOBase, 'tell')` is False (oracle: True, C-level
  `_io._IOBase.tell`). Subclassing it (gzip.py:147 `class GzipFile(_streams.BaseStream)`,
  BaseStream = `vendored_stdlib/compression/_common/_streams.py:9 BaseStream(io.BufferedIOBase)`)
  yields a class with no `tell` in the MRO.
- Cause sites:
  - `crates/ap-run/src/builtins.rs:3148-3187` — the io ABCs (IOBase/RawIOBase/BufferedIOBase/
    TextIOBase) are structural isinstance markers, not real base classes carrying the CPython
    IOBase method defaults (`tell`, `seekable`, `__enter__/__exit__`, closed-semantics...).
  - Downstream effect chain: tarfile 'w:gz'/'r:gz' (gzopen), and via zt12 also 'w:bz2'/'w:xz'
    (see cluster C). zt13 (ReadError on garbage) and zt14/zt16 (plain 'w' tars) die because
    TarFile.open probes candidate modes through the gzip path (`tarfile.py:2041 taropen` ←
    `1876`) before/at the plain-tar fallback.

### RED cluster C — bz2.BZ2File / lzma.LZMAFile ctors reject args (zt12 partial: w:bz2, w:xz)

- `bz2.BZ2File('/tmp/t.bz2', 'w')` → `TypeError: BZ2File() takes no arguments`
  (oracle: constructs fine). Same for `lzma.LZMAFile` (`bz2_lzma.rs:306` band).
- Cause site: `crates/ap-run/src/bz2_lzma.rs:81-83` — BZ2File/BZ2Compressor/BZ2Decompressor
  are installed via `install_plain_class` (gh #345, names exist for isinstance/dir) with NO
  `__init__` accepting `(filename, mode, ...)`; the native face raises NotImplementedError
  only when its own fn arm is reached (`bz2_lzma.rs:156-159`), but the class-object ctor path
  fails earlier with TypeError. The vendored shim `vendored_stdlib/bz2.py:17-36` HAS the
  proper `__init__(filename, mode=...)` (raising NotImplementedError lazily on read/write)
  but is never exec'd: `bz2`/`lzma` are NOT in the augment_with_vendored name list
  (`crates/ap-run/src/importer.rs:1309-1381`).
- zt12 shows the full matrix: `w` fails AttributeError (cluster B), `w:gz` fails
  AttributeError (cluster B), `w:bz2`/`w:xz` fail TypeError (this cluster).

## Writer-corruption severity note

Cluster A is the highest-risk finding for the pip band: zipfile ZIP_DEFLATED writes SILENTLY
produce corrupt archives (rc=0, no exception) — a pip-adjacent workload building a wheel
would emit a broken artifact with no error at write time.
