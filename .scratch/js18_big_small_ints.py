import json
big = 123456789012345678901234567890
print(json.dumps(big))
print(json.loads(json.dumps(big)) == big)
print(json.dumps([0, -0, 10 ** 30]))
print(json.loads('0'))
print(json.loads('-0'))
