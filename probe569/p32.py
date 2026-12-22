# __set_name__ via type() creation of a SUBCLASS (metaclass = EnumType-like)
class P6:
    def __set_name__(self, owner, name):
        print("P6 fires")
class Base(type):
    pass
# subclass creation via 'class' statement inherits metaclass
class A(metaclass=Base):
    pass
# now create B via calling Base directly (functional route)
B = Base("B", (A,), {"y": P6()})
print("B keys:", list(B.__dict__.keys()))
# also direct metaclass with no bases
C = Base("C", (), {"y": P6()})
print("C keys:", list(C.__dict__.keys()))
