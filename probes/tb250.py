def raise_at_late_line():
    x = 1
    y = 2
    z = 3
    a = 4
    b = 5
    c = 6
    return 1/0


try:
    raise_at_late_line()
except ZeroDivisionError as e:
    tb = e.__traceback__
    while tb is not None:
        code = tb.tb_frame.f_code
        print("FRAME", code.co_name, "lineno=", tb.tb_lineno, "file=", code.co_filename.rsplit('/',1)[-1])
        tb = tb.tb_next
