from functools import cmp_to_key
def cmp(a, b):
    return (a > b) - (a < b)
print(sorted([3,1,2], key=cmp_to_key(cmp)))
words = ['bb', 'a', 'ccc']
print(sorted(words, key=cmp_to_key(lambda x, y: len(x) - len(y))))
k = cmp_to_key(cmp)(5)
print(k == cmp_to_key(cmp)(5), k < cmp_to_key(cmp)(6))
