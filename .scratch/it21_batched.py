from itertools import batched
print(list(batched('ABCDEFG', 3)))
print(list(batched([1,2,3,4], 2)))
try:
    list(batched('AB', 0))
except ValueError as e:
    print('ValueError:', e)
