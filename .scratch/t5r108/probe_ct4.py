import ctypes
libc = ctypes.CDLL(None)
rw = libc.apx_read_words
so = ctypes.CDLL("/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so")
# PyInit__multiarray_umath is exported: its address gives us the image slide.
init = so.PyInit__multiarray_umath
print("INIT marker obtained")
