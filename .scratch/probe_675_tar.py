"""gh #675 row 1 probe: tarfile.extractfile() ExFileObject read-through.

Usage:
  python3 .scratch/probe_675_tar.py          # CPython oracle
  ap-run   .scratch/probe_675_tar.py         # antipythony

Byte-exact PASS criterion: the extracted payload matches the packed bytes
and RC=0. On antipythony (pre-fix) the read returns empty/garbage because
ExFileObject.__init__ parks the _FileInFile on the DISCARDED instance
(native-stream park arm at classes.rs:9743 runs the native ctor instead of
letting super().__init__(fileobj) land the raw on the survivor).
"""
import io
import sys
import tarfile

data = b"hello tar world\nsecond line here\n"

buf = io.BytesIO()
with tarfile.open(fileobj=buf, mode="w") as tf:
    ti = tarfile.TarInfo("a.txt")
    ti.size = len(data)
    tf.addfile(ti, io.BytesIO(data))

buf.seek(0)
with tarfile.open(fileobj=buf, mode="r") as tf:
    f = tf.extractfile(tf.getmember("a.txt"))
    out = f.read()

ok = out == data
print("LEN", len(out))
print("DATA", out)
print("PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
