import numpy
print("NUMPY-OK", numpy.__version__)
import numpy.dtypes as dt
names = ("BoolDType","ByteDType","UByteDType","ShortDType","UShortDType","IntDType","UIntDType","LongDType","ULongDType","LongLongDType","ULongLongDType","HalfDType","FloatDType","DoubleDType","LongDoubleDType","CFloatDType","CDoubleDType","CLongDoubleDType","ObjectDType","DatetimeDType","TimedeltaDType","StringDType","VoidDType","BytesDType","UnicodeDType")
registered = [n for n in names if hasattr(dt, n)]
print("DTYPES-REGISTERED", len(registered))
