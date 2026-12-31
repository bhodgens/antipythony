import json
print(json.dumps({1: 'a', 2: 'b'}))
print(json.dumps({True: 't', False: 'f'}))
print(json.dumps({None: 'n'}))
try:
    json.dumps({1.5: 'x'})
except TypeError as e:
    print('TypeError:', e)
