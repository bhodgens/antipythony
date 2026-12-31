import sys
# wall1: sys.set_int_max_str_digits boundary (CPython 3.14: 0 or >= 640 accepted)
try:
    sys.set_int_max_str_digits(700)
    print("set700 ok")
except ValueError as e:
    print("set700 ValueError:", e)
try:
    sys.set_int_max_str_digits(640)
    print("set640 ok")
except ValueError as e:
    print("set640 ValueError:", e)
try:
    sys.set_int_max_str_digits(0)
    print("set0 ok")
except ValueError as e:
    print("set0 ValueError:", e)
try:
    sys.set_int_max_str_digits(100)
    print("set100 ok")
except ValueError as e:
    print("set100 ValueError:", e)
