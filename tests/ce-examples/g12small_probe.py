# G12 RSS probe: create + release many NO-PAYLOAD instances (control).
# Max-RSS is read externally via `/usr/bin/time -l`.
import g12pay

N = 100000
for i in range(N):
    s = g12pay.Small()
    del s
print("g12-small done N=%d" % N)
