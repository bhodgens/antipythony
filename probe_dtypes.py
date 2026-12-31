import sys
try:
    import numpy.dtypes as dt
    names = ("BoolDType", "ByteDType", "UByteDType", "ShortDType",
    "UShortDType", "IntDType", "UIntDType", "LongDType", "ULongDType",
    "LongLongDType", "ULongLongDType", "HalfDType", "FloatDType",
    "DoubleDType", "LongDoubleDType", "CFloatDType", "CDoubleDType",
    "CLongDoubleDType", "ObjectDType", "DatetimeDType", "TimedeltaDType",
    "StringDType", "VoidDType", "BytesDType", "UnicodeDType")
    registered = [n for n in names if hasattr(dt, n)]
    print("DTYPES-REGISTERED", len(registered))
except Exception as e:
    print("DTYPES-BEHIND-WALL", "as a data type" in str(e))
import numpy as np
print("NUMPY-OK", np.__version__)
