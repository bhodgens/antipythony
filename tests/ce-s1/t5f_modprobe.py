import sys
import t5frame as w
f = w.getframe()
g = sys._getframe(0).f_globals
print("f_locals is globals:", f.f_locals is g)
