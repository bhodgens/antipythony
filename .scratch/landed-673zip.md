# ZIPFIX landed - gh #673 zip/tar band: io ABC IOBase defaults (tarfile
gz unblocked), zlib wbits respect (ZIP_DEFLATED round-trip green),
bz2/lzma file ctors (2026-12-31, main @ 15be281dd)

Landed 15be281dd (cherry-picked 83348833f from fix/673-zipband, linear,
fmt-clean, gh673 pins 18/18 + gh650 15/0 + gh661 15/0 + gh662_668 12/0
verified, push verified).

## THE THREE FIXES
(1) io ABC IOBase method defaults: the interned io ABC faces carry the
full IOBase default method set + a real closed getset; interp.rs
__ap_io_base_ dispatch answers oracle-3.14.7 semantics; classes.rs
binds the io/bz2/lzma markers to the instance (the unbound-marker UO
was the GzipFile.tell killer) + re-tags native stream ctor results
with the subclass class_ref. tarfile gz/bz2/xz open paths GREEN
(tarfile.py:1876 tell AttributeError RED->GREEN).
(2) zlib wbits: compressobj reads wbits positionally AND as kwarg,
selects zlib/raw/gzip engines (flate2 GzEncoder); out-of-range ->
zlib.error -2; _ZlibDecompressor reads the wbits kwarg (compression
/_common passes {wbits:-MAX_WBITS} via **decomp_args - was ignored,
'incorrect header check') + sys.maxsize alloc clamp. ZIP_DEFLATED
round-trip green (was silent corrupt archives).
(3) bz2/lzma: BZ2File/LZMAFile real __init__ + full streaming face
over the one-shot engines; marker ctors route through call_value_pub
with self (was TypeError takes-no-arguments).

## Pins
gh673_ziptar_differential 18/18: raw-deflate roundtrip + non-0x78
header byte, ZIP_DEFLATED write->read + testzip CRC, oracle-readable
zip shape, tarfile w:gz/r:gz + member size + fileobj seek(512)
read-through, gzip module roundtrip, io ABC default faces, bz2/lzma
roundtrips, tarfile w:bz2/w:xz, ZIP_STORED regression guard.

## Residual (named, priced)
tarfile extractfile() ExFileObject read-through returns b'' - the
io.BufferedReader-subclass instance face loses its raw park
(pre-existing gap below the ABC layer). Everything above it green.
