# Cites: S-05-4 (row struct/os surfaces), A-3 (Class-X umbrella: issue #4)
# Issue #4 umbrella pins (byte-exact vs CPython 3.14.7):
# - struct: bad char -> struct.error "bad char in struct format"; non-int
#   pack arg -> struct.error "required argument is not an integer";
#   non-str fmt -> TypeError "Struct() argument 1 must be a str or bytes
#   object, not int"; short unpack buffer wording.
# - struct.error is catchable as Exception (dotted-name legacy match).
# - open() failure: FileNotFoundError errno/strerror attrs + CPython str().
# enum duplicate/immutability and argparse usage text probes are byte-exact
# (recorded RED-on-main 2026-11-28, closed without changes).
import struct
try:
    struct.calcsize("z")
except Exception as e:
    print(type(e).__name__, repr(str(e)))
try:
    struct.pack("i", "x")
except Exception as e:
    print(type(e).__name__, repr(str(e)))
try:
    struct.calcsize(123)
except Exception as e:
    print(type(e).__name__, repr(str(e)))
try:
    struct.unpack("i", b"ab")
except Exception as e:
    print(type(e).__name__, repr(str(e)))
try:
    struct.unpack("i", 5)
except Exception as e:
    print(type(e).__name__, repr(str(e)))
try:
    open("/nonexistent-dir-xyz-issue4/file", "r")
except OSError as e:
    print(type(e).__name__, e.errno, repr(e.strerror))
