from itertools import islice, count, cycle
print(list(islice(count(10), 5)))
print(list(islice(cycle('ab'), 6)))
print(list(islice(count(), 0, 10, 3)))
