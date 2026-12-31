import math
# timemodule.c darwin branch: res = (ts_nsec_scaled + 999) / 1000 (in NS),
# then res / 1e9. ns_scaled for the mach tick = 1000 * numer/denom = 41.666...
ns = 1000.0 * 125 / 3  # 41.6666...
res_ns = (ns + 999.0) / 1000.0
print("formula A:", repr(res_ns / 1e9))
# alternative: integer ceil of ns
print("formula B:", repr(math.ceil(ns) / 1e9))
# alt: res_ns = (41 + 999)/1000 = 1.04?? no.
# CPython 3.14 darwin clock_getres branch:
#   res = (ts.tv_nsec * numer / denom + 999) / 1000 -> in NS (int div)
# But tv_nsec from clock_getres(RAW) syscall = 42 (already ns)
# => (42*125/3 + 999)/1000 = (1750+999)/1000 = 2 (int div 2749/1000=2)?
print("formula C:", repr(int((42.0*125/3 + 999)/1000)/1e9))
# mach tick ns: what if scaled = tv_nsec(1000?) no. Try: raw syscall returns
# tv_nsec=42; then (42 + 999)/1000 = 1 (int div) -> 1e-9? too small.
print("formula D:", repr(int((42+999)/1000)/1e9))
