from functools import reduce
import operator
print(reduce(operator.add, [1,2,3,4]))
print(reduce(operator.add, [1,2,3,4], 10))
print(reduce(lambda a,b: a*b, range(1,6)))
try:
    reduce(operator.add, [])
except TypeError as e:
    print('TypeError:', str(e)[:60])
print(reduce(operator.add, [], 0))
