def classify(n):
    if n < 0:
        return "neg"
    elif n == 0:
        return "zero"
    else:
        return "pos"

a = classify(-5)
b = classify(0)
c = classify(7)
ok = True and not False
both = (1 < 2) and (2 < 3) or (3 < 2)
total = 0
i = 0
while i < 5:
    total = total + i
    i += 1
print(a, b, c, ok, both, total)
