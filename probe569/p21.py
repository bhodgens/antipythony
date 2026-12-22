import enum
C = enum.Enum("Color", "RED GREEN")
print("repr-str:", str(C), "| repr:", repr(C))
print("members:", str(list(C)))
m = C.RED
print("m repr:", repr(m))
print("m str:", str(m))
print("len:", end=" ")
try:
    print(len(C))
except Exception as e:
    print("ERR", e)
print("call:", end=" ")
try:
    print(repr(C(1)))
except Exception as e:
    print("ERR", e)
