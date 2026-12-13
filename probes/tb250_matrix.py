def f_explicit_raise():
    a = 1
    b = 2
    c = 3
    d = 4
    raise ValueError("kaboom")


def f_div_zero():
    x = 10
    y = 20
    z = 30
    return x / 0


def f_attr_err():
    o = "s"
    q = 1
    return o.nope


def f_key_err():
    d = {1: 2}
    e = 3
    return d[99]


def f_caller():
    # the raise happens in the CALLEE; caller line = the call line
    return f_callee()


def f_callee():
    m = 1
    n = 2
    o = 3
    p = 4
    raise TypeError("deep")


def f_reraise():
    try:
        a = 1
        b = 2
        raise KeyError("inner")
    except KeyError:
        c = 3
        d = 4
        raise


CASES = [
    ("explicit_raise", f_explicit_raise, "ValueError"),
    ("div_zero", f_div_zero, "ZeroDivisionError"),
    ("attr_err", f_attr_err, "AttributeError"),
    ("key_err", f_key_err, "KeyError"),
    ("deep_call", f_caller, "TypeError"),
    ("reraise", f_reraise, "KeyError"),
]

results = []
for name, fn, _cls in CASES:
    try:
        fn()
        results.append(name + ": NO-RAISE (BAD)")
    except Exception as e:
        tb = e.__traceback__
        frames = []
        while tb is not None:
            code = tb.tb_frame.f_code
            frames.append(f"{code.co_name}@{tb.tb_lineno}")
            tb = tb.tb_next
        results.append(name + ": " + " <- ".join(frames))

for r in results:
    print(r)
