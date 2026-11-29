# G12 RSS probe: create + release many payload-bearing instances. Max-RSS is
# read externally via `/usr/bin/time -l`.
import g12pay

N = 100000
for i in range(N):
    c = g12pay.Chunk()
    del c
print("g12 done N=%d" % N)
