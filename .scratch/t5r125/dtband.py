try:
    import numpy.dtypes as dt
    names = ("BoolDType","ByteDType","UByteDType","ShortDType","UShortDType","IntDType","UIntDType","LongDType","ULongDType","LongLongDType","ULongLongDType","HalfDType","FloatDType","DoubleDType","LongDoubleDType","CFloatDType","CDoubleDType")
    registered = [n for n in names if hasattr(dt, n)]
    print("DTYPES-REGISTERED", len(registered))
except Exception as e:
    print("DTBAND-ERR", type(e).__name__, str(e)[:80])
