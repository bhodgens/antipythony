from collections import ChainMap
a = {'x': 1, 'y': 2}
b = {'y': 3, 'z': 4}
cm = ChainMap(a, b)
print(cm['x'], cm['y'], cm['z'])
print(cm.maps)
cm['y'] = 99
print(a)
print(cm.parents)
print(cm.new_child({'w': 0})['w'])
