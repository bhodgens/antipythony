from collections import OrderedDict
od = OrderedDict([('a', 1), ('b', 2), ('c', 3)])
od.move_to_end('b')
print(list(od.items()))
od.move_to_end('a', last=False)
print(list(od.items()))
try:
    od.move_to_end('zz')
except KeyError as e:
    print('KeyError:', e)
