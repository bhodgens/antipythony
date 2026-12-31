from itertools import repeat
print(list(repeat('x', 3)))
print(list(repeat(9, 0)))
r = repeat([1], 2)
a = next(r); a.append(2)
print(a, next(r))
