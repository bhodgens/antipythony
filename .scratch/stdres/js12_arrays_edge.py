import json
print(json.dumps([]))
print(json.loads('[]'))
print(json.dumps([[], [[]], [[1]]]))
print(json.loads('[[["x"]]]'))
print(json.loads(' [ 1 , 2 ] '))
