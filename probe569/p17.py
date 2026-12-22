import enum
class C(enum.Enum):
    A = 1
    B = 2
print("meta-attr-len:", repr(C.__len__))
print("call:", C.__len__())
class MetaLen(type):
    def __len__(cls):
        return 5
class C1(metaclass=MetaLen):
    pass
print("user-meta-len-attr:", repr(C1.__len__))
print("user-meta-len-call:", C1.__len__())
