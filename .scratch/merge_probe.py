from enum import Enum
class B(str, Enum):
    A = "a"
print("ok", B.A, B.A.value, B.__bases__[0] is str)
