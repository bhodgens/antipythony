#!/usr/bin/env python3
"""Differential probe for leaf ppfix-perf: zlib.decompress + hashlib.

Runs identically under CPython 3.14 and antipythony; stdout lines are
compared byte-exact by the driver.

Input: the driver pre-generates DATAFILE (seeded, identical for both sides)
to avoid interpreter loop-speed differences polluting the matrix.
Sizes 0..64, 1KiB, 48KiB, 1MiB slices; zlib roundtrip at levels 1/6 with
wbits 15 / -15 / 47(gzip); hashlib digests for every native algorithm;
corrupt-data / truncated / garbage exception texts; wbits error text.

gh #264: the CORRUPT rows are built from SHARED hand-crafted zlib streams
(deterministic pure-python bit-writer + adler32, no zlib.compress), so both
interpreters decode byte-identical corrupt inputs and only the error-message
text is under test. The previous shape corrupted each side's own
zlib.compress output — since the two compressors emit different (both valid)
deflate bytes, the two sides were decoding DIFFERENT corrupt streams and the
rows could never align.
"""
import os
import sys
import zlib
import hashlib

DATAFILE = (
    sys.argv[1]
    if len(sys.argv) > 1
    else os.path.join(os.path.dirname(os.path.abspath(__file__)), "pfz_data.bin")
)


def digest_line(tag, data):
    algos = [
        ("md5", hashlib.md5), ("sha1", hashlib.sha1),
        ("sha224", hashlib.sha224), ("sha256", hashlib.sha256),
        ("sha384", hashlib.sha384), ("sha512", hashlib.sha512),
        ("sha3_256", hashlib.sha3_256), ("blake2b", hashlib.blake2b),
        ("blake2s", hashlib.blake2s),
    ]
    parts = []
    for name, fn in algos:
        parts.append("%s=%s" % (name, fn(data).hexdigest()))
    print("%s | %s" % (tag, " ".join(parts)))


def adler32_py(data):
    # pure-python adler32 (deterministic, identical under both interpreters)
    a, b = 1, 0
    for byte in data:
        a = (a + byte) % 65521
        b = (b + a) % 65521
    return (b << 16) | a


class _BitWriter:
    """Deflate bit writer: non-huffman fields LSB-first, huffman codes MSB-first."""

    def __init__(self):
        self.acc = 0
        self.nbits = 0
        self.out = bytearray()

    def w_lsb(self, val, n):
        for i in range(n):
            self.acc |= ((val >> i) & 1) << self.nbits
            self.nbits += 1
            if self.nbits == 8:
                self.out.append(self.acc & 0xFF)
                self.acc = 0
                self.nbits = 0

    def w_msb(self, code, n):
        for i in range(n - 1, -1, -1):
            self.acc |= ((code >> i) & 1) << self.nbits
            self.nbits += 1
            if self.nbits == 8:
                self.out.append(self.acc & 0xFF)
                self.acc = 0
                self.nbits = 0

    def finish(self):
        if self.nbits:
            self.out.append(self.acc & 0xFF)
        return bytes(self.out)


def _wrap(raw, adler):
    return bytes([0x78, 0x01]) + raw + adler.to_bytes(4, "big")


def _stored_zlib(data):
    bw = _BitWriter()
    bw.w_lsb(1, 3)  # BFINAL=1, BTYPE=00 stored (pads to byte boundary below)
    bw.finish()
    # stored block: byte-align, then LEN/NLEN complement
    n = len(data)
    body = bytes([0x01, n & 0xFF, (n >> 8) & 0xFF, (~n) & 0xFF, ((~n) >> 8) & 0xFF]) + data
    return _wrap(body, adler32_py(data))


def _dist_too_far():
    # fixed-huffman block: length code 257 (len 3) + distance code 0 with NO
    # output produced yet -> distance exceeds output window.
    bw = _BitWriter()
    bw.w_lsb(3, 3)  # BFINAL=1, BTYPE=01 fixed
    bw.w_msb(0b0000001, 7)  # length code 257 (base length 3)
    bw.w_msb(0, 5)  # distance code 0 (dist 1)
    bw.w_msb(0, 7)  # EOB
    return _wrap(bw.finish(), 1)


def _invalid_dist_code():
    bw = _BitWriter()
    bw.w_lsb(3, 3)
    bw.w_msb(0x30 + 0x41, 8)  # literal 'A'
    bw.w_msb(0b0000001, 7)  # length code 257
    bw.w_msb(30, 5)  # distance code 30: invalid
    bw.w_msb(0, 7)
    return _wrap(bw.finish(), 0)


def _invalid_litlen_code():
    bw = _BitWriter()
    bw.w_lsb(3, 3)
    bw.w_msb(0xC6, 8)  # length code 286: invalid
    bw.w_msb(0, 7)
    return _wrap(bw.finish(), 0)


def _invalid_block_type():
    bw = _BitWriter()
    bw.w_lsb(7, 3)  # BFINAL=1, BTYPE=11: invalid
    bw.w_msb(0, 7)
    return _wrap(bw.finish(), 0)


def _flip(buf, i):
    b = bytearray(buf)
    b[i] ^= 0xFF
    return bytes(b)


def dec_line(tag, compressed, wbits=None):
    try:
        if wbits is None:
            out = zlib.decompress(compressed)
        else:
            out = zlib.decompress(compressed, wbits)
        print("%s OK len=%d sha=%s" % (tag, len(out), hashlib.sha256(out).hexdigest()))
    except zlib.error as e:
        print("%s ZLIBERR %r" % (tag, str(e)))
    except Exception as e:  # noqa: BLE001 - differential: any divergence shows
        print("%s OTHERERR %s %r" % (tag, type(e).__name__, str(e)))


def corrupt_lines():
    """gh #264 CORRUPT rows: shared hand-built corrupt streams (identical bytes
    under both interpreters), covering the full CPython -3 dialect."""
    shared = bytes(range(200)) * 4  # deterministic payload, no datafile dependency
    z = _stored_zlib(shared)
    dec_line("CORRUPT-HDR", _flip(z, 0))  # bad CMF -> incorrect header check
    dec_line("CORRUPT-DATA", _flip(z, 10))  # bad payload byte -> incorrect data check
    dec_line("CORRUPT-LEN", _flip(z, 3))  # bad LEN/NLEN -> invalid stored block lengths
    dec_line("CORRUPT-TRUNC", z[:-4])  # short stream -> incomplete or truncated
    dec_line("CORRUPT-DISTFAR", _dist_too_far())
    dec_line("CORRUPT-DISTCODE", _invalid_dist_code())
    dec_line("CORRUPT-LITLEN", _invalid_litlen_code())
    dec_line("CORRUPT-BTYPE", _invalid_block_type())
    # checksum of a VALID stored stream must roundtrip identically too
    dec_line("CORRUPT-OK-BASELINE", z)


def main():
    with open(DATAFILE, "rb") as f:
        blob = f.read()
    sizes = list(range(0, 65)) + [1024, 48 * 1024, 1024 * 1024]
    for n in sizes:
        data = blob[:n]
        digest_line("RAW n=%d" % n, data)
        for level in (1, 6):
            z = zlib.compress(data, level)
            dec_line("Z n=%d lvl=%d" % (n, level), z)
            raw = z[2:-4]  # strip zlib header+adler -> raw deflate
            dec_line("RAWDEC n=%d lvl=%d" % (n, level), raw, -15)
            # truncated stream (per-side compress output; -5 text is input-shape
            # determined, aligns across sides)
            if len(z) > 6:
                dec_line("TRUNC n=%d lvl=%d" % (n, level), z[: len(z) - 3])
            # garbage (not a zlib stream at all)
            dec_line("GARBAGE n=%d lvl=%d" % (n, level), data[: min(n, 16)])
        # gzip container (wbits 25..47 arm)
        try:
            gz = zlib.compress(data, 6, 31)
            dec_line("GZ n=%d" % n, gz, 47)
        except Exception as e:  # noqa: BLE001
            print("GZ n=%d MAKEERR %s %r" % (n, type(e).__name__, str(e)))
    # gh #264 shared corrupt-stream rows
    corrupt_lines()
    # wbits error text (wbits=1 is invalid for decompress)
    data = blob[:64]
    dec_line("WBITS-BAD", zlib.compress(data, 6), 1)
    print("DONE")


if __name__ == "__main__":
    main()
