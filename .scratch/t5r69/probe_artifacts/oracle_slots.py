import ctypes, sys
sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")
import numpy as np
d = np.dtype("float64")
addr = id(d)
def rd(a, off):
    return ctypes.c_uint64.from_address(a+off).value
print("descr+0x3a8:", hex(rd(addr,0x3a8)))
print("descr+0x3c8:", hex(rd(addr,0x3c8)))
s = rd(addr,0x3c8)
for off in (0,8,0x10,0x18):
    print("slots+%x:"%off, hex(rd(s,off)) if s else 0)
