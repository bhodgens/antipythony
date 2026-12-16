def f(a, b):
    t = (a + b) * 2
    t = t - (a - b) // 3
    t = t + (t // 7) - (t % 11)
    t = t * 3 - b
    t = t // 5 + a
    return t
acc = 0
for k in range(60000):
    acc = acc + (f(900000000000000000, k) & 255)
print(acc)
print(acc)
print(acc)
print(acc)
print(acc)
print(acc)
print(acc)
print(acc)
print(acc)
print(acc)
print(acc)
