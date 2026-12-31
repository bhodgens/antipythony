import signal
print("signal int face:", signal.SIGTERM == 15, signal.SIGTERM != 15)
import enum
class I(enum.IntEnum):
    X = 7
print("intenum:", I.X == 7, I.X != 7, I.X == 8, I.X != 8)
from enum import IntFlag
class F(IntFlag):
    R = 4
print("intflag:", F.R == 4, F.R != 4)
class P:
    def __init__(self):
        self.__ap_int__ = 5
    def __int__(self):
        return 5
p = P()
print("apint:", p == 5, p != 5)
