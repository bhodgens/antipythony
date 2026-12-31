from itertools import permutations
print(list(permutations('AB')))
print(list(permutations([1,2,3], 2)))
print(list(permutations([], 0)))
print(len(list(permutations(range(5)))))
