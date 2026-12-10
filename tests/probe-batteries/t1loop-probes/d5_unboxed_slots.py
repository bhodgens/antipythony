# D5 differential battery: unboxed-slot region body exactness vs CPython 3.14.
# Shapes pinned by the D5 brief: overflow side-exit boundary, str-key loop
# mid-region side-exit, bool-as-int, loop var escaping the region boxed,
# nested loops, break/continue through the typed body.
# Truth table VERIFIED against /opt/homebrew/bin/python3.14 (2026-12-06):
#
#   overflow boundary:
#   big= 9223372036854775900
#   str-key side-exit:
#   count= 2 first-str= str
#   bool loop:
#   bs= 8
#   escape:
#   escaped= 7
#   nested:
#   pairs= 9
#   break/continue:
#   br= 1 cont= 1


def overflow_loop():
    n = 9223372036854775800
    i = 0
    while i < 100:
        n += 1
        i += 1
    return n


def str_key_loop(d):
    count = 0
    first = None
    for k in d:
        count += 1
        if first is None:
            first = k
    return (count, first)


def bool_loop():
    n = 0
    flag = True
    i = 0
    while i < 4:
        if flag:
            n += 2
        i += 1
    return n


def escape_loop(keys):
    k = None
    for kk in keys:
        k = kk
    return k


def nested_loop(a, b):
    pairs = 0
    for x in a:
        for y in b:
            pairs += 1
    return pairs


def break_continue(keys):
    br = 0
    cont = 0
    for k in keys:
        if k == 3:
            br += 1
            break
        if k % 2 == 0:
            continue
        cont += 1
    return (br, cont)


def main():
    print("overflow boundary:")
    print("big=", overflow_loop())
    str_d = {}
    str_d["str"] = 1
    str_d["more"] = 2
    c, f = str_key_loop(str_d)
    print("str-key side-exit:")
    print("count=", c, "first-str=", f)
    print("bool loop:")
    print("bs=", bool_loop())
    print("escape:")
    print("escaped=", escape_loop([5, 6, 7]))
    a = [1, 2, 3]
    b = [4, 5, 6]
    print("nested:")
    print("pairs=", nested_loop(a, b))
    print("break/continue:")
    br, cont = break_continue([1, 2, 3, 4, 5, 6])
    print("br=", br, "cont=", cont)


main()
