# Decode the MISS key's full identity (base from r97_gptd11 [r82] row)
import re, subprocess
out = subprocess.run(["bash","-c","grep -m1 'ob diag' /tmp/r97_gptd11.txt"],capture_output=True,text=True).stdout
m = re.search(r"base=(0x[0-9a-f]+)", out)
base = int(m.group(1), 16)
kw0 = 0x10a1d11d7
kob = 0x10a402468
kc8 = 0x94a247600
kb8 = 0x10a3f91a8
print("base:", hex(base))
print("kw0 rel:", hex(kw0-base), "(discover=0xd1038; +0x19f)")
print("kob rel:", hex(kob-base), "(PyArrayDTypeMeta_Type=0x302468)")
print("kc8:", hex(kc8), "heap band:", hex(kc8-base))
print("kb8 rel:", hex(kb8-base), "(pylong_arrtype=0x2f9828? float descr 0x2f5470?)")
print("check kb8 == base+0x2f9828?", kb8 == base+0x2f9828)
print("check kb8 == base+0x2f5470?", kb8 == base+0x2f5470)
