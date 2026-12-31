from itertools import cycle, islice
print(list(islice(cycle('ABCD'), 7)))
c = cycle([1])
print([next(c) for _ in range(3)])
print(list(islice(cycle([]), 2)))
