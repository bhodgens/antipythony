from collections import OrderedDict
od = OrderedDict([('a', 1), ('b', 2), ('c', 3)])
print(od.popitem())
print(od.popitem(last=False))
print(od)
try:
    od.popitem()
    od.popitem()
except KeyError as e:
    print('KeyError:', e)
