base = 0x10ace8000  # from [r82] ob diag in r97_gptd8
kw = 0x10adb91d7
kob = 0x10afea468
print("kw rel:", hex(kw - base))
print("kob rel:", hex(kob - base))
# earlier run (gptd7): kw0 values 0x10e9f9075..09e; find that run's base from its [r82] row
# base7 unknown here; but rel offsets are what matter: 0x...075 abs minus its base abs.
# In gptd8: kob rel computed above. In gptd7 the kob=0x10ec2a468 and the same rob=0x107652498.
# If kob is numpy's PyArrayDTypeMeta_Type static: rel = 0x302468 expected.
print("check: kob rel expected 0x302468 (PyArrayDTypeMeta_Type)")
