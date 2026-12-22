import enum
print("EE-type:", type(enum.Enum))
print("EE-name:", type(enum.Enum).__name__)
print("EE-mro:", [c.__name__ for c in type(enum.Enum).__mro__])
try:
    print("EE-callable:", callable(type(enum.Enum).__dict__.get("__call__")))
except Exception as e:
    print("EE-dict-err:", e)
print("EE-dict-keys:", sorted(k for k in type(enum.Enum).__dict__.keys() if not k.startswith("_")))
import sys
print("EE-mod-dict-keys:", sorted(k for k in enum.EnumType.__dict__.keys() if not k.startswith("_")))
