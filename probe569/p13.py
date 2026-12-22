import enum
class C(enum.Enum):
    A = 1
print("type(C):", type(C))
print("type(C).__name__:", type(C).__name__)
print("is EnumType:", type(C) is enum.EnumType)
print("dict has __len__:", "__len__" in enum.EnumType.__dict__)
print("dict has __str__:", "__str__" in enum.EnumType.__dict__)
print("dict has __repr__:", "__repr__" in enum.EnumType.__dict__)
print("dict has __call__:", "__call__" in enum.EnumType.__dict__)
print("dict has __getitem__:", "__getitem__" in enum.EnumType.__dict__)
print("dict has __iter__:", "__iter__" in enum.EnumType.__dict__)
print("dict has __contains__:", "__contains__" in enum.EnumType.__dict__)
print("C.__len__:", C.__len__)
