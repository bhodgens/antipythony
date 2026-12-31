import json
from decimal import Decimal
print(json.loads('[1.5, 2.0]', parse_float=Decimal))
print(json.loads('{"n": 100000000000000000000}', parse_int=str))
print(json.loads('[1.5]', parse_float=lambda s: s + '!'))
