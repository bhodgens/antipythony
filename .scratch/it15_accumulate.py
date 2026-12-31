from itertools import accumulate
print(list(accumulate([1,2,3,4])))
import operator
print(list(accumulate([1,2,3,4], operator.mul)))
print(list(accumulate([1,2,3], initial=10)))
print(list(accumulate([])))
