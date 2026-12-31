import json
print(json.dumps([float('inf'), float('-inf'), float('nan')]))
print(json.loads('[Infinity, -Infinity, NaN]'))
try:
    json.dumps(float('inf'), allow_nan=False)
except ValueError as e:
    print('ValueError:', e)
