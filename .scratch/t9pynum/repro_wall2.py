import pickle, decimal
# wall2: pickle round-trip of large int and Decimal
try:
    big = 10 ** 90 + 42
    back = pickle.loads(pickle.dumps(big))
    print("int ok", back == big, str(back)[-6:])
except Exception as e:
    print("int FAIL", type(e).__name__, e)
try:
    d = decimal.Decimal("2.718281828459045")
    back = pickle.loads(pickle.dumps(d))
    print("dec ok", str(back), type(back).__module__)
except Exception as e:
    print("dec FAIL", type(e).__name__, e)
try:
    small = 42
    back = pickle.loads(pickle.dumps(small))
    print("small ok", back == 42)
except Exception as e:
    print("small FAIL", type(e).__name__, e)
