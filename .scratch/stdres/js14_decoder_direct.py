import json
d = json.JSONDecoder()
print(d.decode('{"a": [1, 2.5, null, true]}'))
print(d.decode('   {}  '))
try:
    d.decode('nope')
except json.JSONDecodeError as e:
    print('JSONDecodeError:', e)
