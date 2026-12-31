from itertools import batched
print(list(batched('ABCDEF', 4)))
print(list(batched([1,2,3], 2, strict=True)))
try:
    list(batched([1,2,3], 2, strict=True))
except ValueError as e:
    print('ValueError:', e)
