from urllib.parse import urlencode
print(urlencode({'a': '1', 'b': 'x y'}))
print(urlencode([('a', '1'), ('a', '2')]))
print(urlencode({'q': 'a+b'}, quote_via=str.replace) if False else urlencode({'q': 'a b&c'}, safe=''))
