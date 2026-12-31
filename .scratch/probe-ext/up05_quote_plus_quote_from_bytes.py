from urllib.parse import quote_plus, quote_from_bytes
print(quote_plus('hello world&more'))
print(quote_plus('a b', safe=''))
print(quote_from_bytes(b'\x01\x02\xff'))
try:
    quote_from_bytes('str')
except TypeError as e:
    print('TypeError:', e)
