import ctypes
libc = ctypes.CDLL(None)
rw = libc.apx_read_words
print("RW-OK", rw is not None)
so = ctypes.CDLL("/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so")
print("SO-OK")
try:
    fp = so.FLOAT_Descr
    print("FD", repr(fp)[:100])
except Exception as ex:
    print("FD-ERR", type(ex).__name__, str(ex)[:120])
try:
    fn = so.PyArray_FillWithScalar
    print("FWSC", repr(fn)[:100])
except Exception as ex:
    print("FWSC-ERR", type(ex).__name__, str(ex)[:120])
