# ZIPFIX — gh #673 zip/tar band (fix/673-zipband, commit 83348833f on tip 55fbd9dff)

## Fixes (order 2 -> 1 -> 3), all RED->GREEN on the built release binary

### (2) io ABC IOBase method defaults
- builtins.rs interned_type arm: IOBase/RawIOBase/BufferedIOBase/TextIOBase now
  carry the CPython IOBase default surface (close/flush/tell/seek/readable/
  writable/seekable/fileno/isatty/truncate/readline/writelines/read) plus a
  REAL `closed` getset descriptor (fget reads <closed>/<iobase_closed>,
  fset stores <iobase_closed> — zipfile._ZipWriteFile does self.closed=False).
- interp.rs `__ap_io_base_` arm answers per oracle 3.14.7: tell delegates to
  _buffer/<raw> then <iobase_pos>, else UnsupportedOperation('seek');
  predicates False; fileno/seek/truncate UnsupportedOperation;
  RawIOBase.read NotImplementedError; Buffered/Text read UO('read').
- classes.rs: `__ap_io_base_` markers BIND to the instance (unbound they saw
  empty args and answered UO unconditionally) — this was the GzipFile.tell ->
  super().tell() killer.
- classes.rs stream-base ctor: re-tags the native ctor result with the
  SUBCLASS class_ref; interp.rs `__ap_base_<base>__init__` parks non-native
  raws as `<raw>`.
- Effect: tarfile w:gz/r:gz/bz2/xz open paths (tarfile.py:1876 tell) unblocked;
  gzip module round-trip green; zipfile ZIP_DEFLATED write->read green (the
  _ZipWriteFile.closed setter was the blocker there).

### (1) zlib wbits respect
- builtins_modules.rs compressobj: wbits read positionally (args[2]) AND as
  kwarg; engine selection 9..=15|0 zlib / -15..=-9 RAW / 25..=31 gzip
  (GzEncoder over an in-memory cursor) / out-of-range -> zlib.error -2.
- _ZlibDecompressor: wbits KEYWORD read (compression/_common passes
  {wbits: -MAX_WBITS} through **decomp_args — kwarg was ignored and raw
  streams hit "incorrect header check") + 25..=47 raw band + sys.maxsize
  max_length alloc clamp (readall() loop OOMed at 2^63).
- ZIP_DEFLATED round-trip green (was: silent corrupt archives, oracle-refused
  "invalid stored block lengths").

### (3) bz2/lzma file-class ctors
- bz2_lzma.rs: BZ2File/LZMAFile carry a real __init__ + read/readline/
  readlines/write/close/seek/tell/seekable/readable/writable/flush/
  __enter__/__exit__ face over the one-shot engines (path/BytesIO-backed
  buffer; read-mode decodes at open, write-mode compresses at close).
- classes.rs: marker ctors route through call_value_pub with self (was:
  "{}() takes no arguments"); method markers bind to the instance.

## Pins
crates/ap-cli/tests/gh673_ziptar_differential.rs — 18/18 GREEN differential
vs oracle 3.14.7: raw-deflate roundtrip + header byte, ZIP_DEFLATED
write->read + CRC (testzip), tarfile w:gz/r:gz + member size + fileobj
seek(512) read-through, gzip module roundtrip, io ABC default faces, bz2/lzma
file roundtrips, tarfile w:bz2/w:xz, ZIP_STORED regression guard.

## Gates (rebuilt binary @ 14:51, APX_CE-scrubbed, post-rebase on 55fbd9dff)
- fmt clean
- gh673 pins 18/18; strdtype 11/11; gh650 15/0; gh655 20/0
- gh238 zlib faces 14/0; stdlib_modules 60/0; gh422 stdlib faces 13/0
  (was 3 FAIL on the stale base — 55fbd9dff's re-IntFlag fix); gh327
  class3 14/0 + class2 green; rd_reds residuals 12/12
- zero signal exits; no OOM

## Residual
- tarfile extractfile() ExFileObject read-through returns b'' (io.
  BufferedReader-subclass instance face loses its raw park — the
  instantiate/init replacement mints a native-stream Opaque and the
  super().__init__ park lands on the wrong object; pre-existing gap below
  the ABC layer). tarfile's OWN fileobj seek/read path is GREEN and byte-
  identical to oracle (write path byte-identical verified). Everything
  above that layer (open/members/getnames/write) green.
