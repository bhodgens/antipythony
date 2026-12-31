from collections import OrderedDict
a = OrderedDict([('a', 1), ('b', 2)])
b = OrderedDict([('b', 2), ('a', 1)])
print(a == b)
print(a == {'a': 1, 'b': 2})
d = {'a': 1, 'b': 2}
print(OrderedDict(d) == d)
