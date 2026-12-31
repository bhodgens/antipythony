import ctypes
libc = ctypes.CDLL(None)
rw = libc.apx_read_words
so = ctypes.CDLL("/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so")
try:
    fd = so._FLOAT_Descr
    print("FD", repr(fd)[:100])
except Exception as ex:
    print("FD-ERR", str(ex)[:150])
