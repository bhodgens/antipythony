from itertools import islice
print(list(islice(range(3), 0, 100)))
print(list(islice(range(3), 5, 2)))
try:
    list(islice(range(3), -1))
except ValueError as e:
    print('ValueError:', e)
