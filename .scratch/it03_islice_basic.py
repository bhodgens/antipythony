from itertools import islice, count
print(list(islice(range(10), 3)))
print(list(islice(range(10), 2, 6)))
print(list(islice(range(10), 1, 8, 2)))
