import enum
# functional API trace
try:
    C = enum.Enum("Color", "RED GREEN")
    print("OK:", repr(C))
except Exception as e:
    import traceback
    traceback.print_exc()
