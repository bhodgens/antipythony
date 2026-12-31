from urllib.parse import urlencode
print(urlencode({}))
print(urlencode({'k': ['v1', 'v2']}, doseq=True))
try:
    urlencode({'k': ['v1', 'v2']})
except TypeError as e:
    print('TypeError:', str(e)[:60])
