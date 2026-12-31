from urllib.parse import parse_qsl, parse_qs
print(parse_qsl('a=1&b=2'))
print(parse_qsl('a=1&a=2'))
print(parse_qs('a=1&b=2&b=3'))
print(parse_qsl(''))
print(parse_qsl('flag'))
