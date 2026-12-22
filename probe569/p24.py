import enum
# Direct __set_name__ call trace: does delattr work inside EnumType.__new__?
try:
    C = enum.Enum("Color", "RED GREEN")
except Exception as e:
    import traceback; traceback.print_exc()
print("class dict sample:", [k for k in C.__dict__ if not k.startswith("__")][:10])
print("_member_names_:", C._member_names_)
