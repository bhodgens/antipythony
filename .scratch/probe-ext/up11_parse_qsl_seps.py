from urllib.parse import parse_qsl
print(parse_qsl('a=1;b=2', separator=';'))
print(parse_qsl('a=1&b=2', separator='&', keep_blank_values=True))
print(parse_qsl('a=&b=2', keep_blank_values=True))
print(parse_qsl('a=%2Bb+c'))
