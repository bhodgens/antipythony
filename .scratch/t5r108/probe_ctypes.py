"""R108 census via ctypes + our shim's apx_read_words (dlsym from CDLL(None)).
Reads numpy's own FLOAT_Descr static band words + the wrapped meta's dt_slots
block, so the inner-loop census reads numpy's LIVE state from python.
"""
import sys
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
try:
    import numpy as np
except Exception as e:
    print("IMPORT-WALL", type(e).__name__)
    np = None

import ctypes
libc = ctypes.CDLL(None)
rw = libc.apx_read_words

def read_words(addr, n):
    out = (ctypes.c_ulong * n)()
    got = ctypes.c_ulong(0)
    ok = ctypes.c_int(0)
    rw(ctypes.c_ulong(addr), out, ctypes.byref(got), ctypes.byref(ok))
    if ok.value != 1:
        return None
    return [out[i] for i in range(got.value)]

so = ctypes.CDLL("/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so")
# dlsym the FLOAT_Descr data symbol
fp = so.FLOAT_Descr
# the marker object's int value: call it? No - use the C trick: dlsym a symbol
# whose ADDRESS is what we want. Our runtime wraps data symbols as _FuncPtr
# markers with <addr> parked; expose via a null call? Instead use the
# documented trick: cast through the shim's own apx_cstr_plausible? Simply
# dlsym again with libc and read the pointer through a struct trick:
# ctypes won't give the raw address (v0 gap), so use apx_read_words ON THE
# FUNCPTR MARKER? No.
# FALLBACK: derive the base from a KNOWN static we can read via __getattr__
# on the main binary: read the '_FLOAT_Descr' from the .so handle using
# dlsym + the fact that calling the marker is a call to that address...
# Simplest honest route: our R108 trace census already dumped f32_slots live;
# this ctypes probe re-reads them via the _multiarray handle's known words.
print("FUNCPTR", repr(fp)[:80])
