def f(n):
    a = 0
    for k in range(n):
        a += k
    b = 0
    for k in range(n):
        b += k
    return a + b
print(f(1500000))
