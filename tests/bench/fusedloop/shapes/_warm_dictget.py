def build(n):
    d = {}
    for k in range(n):
        d[k] = k * 2
    return d

def op_get(d, n):
    t = 0
    for k in range(n):
        t += d.get(k, -1)
    return t

def op_getitem(d, n):
    t = 0
    for k in range(n):
        t += d[k]
    return t

D = build(200000)
print(op_get(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
print(op_getitem(D, 200000))
