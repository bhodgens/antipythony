from urllib.parse import quote
print(quote('café'))
print(quote('日本語'))
print(quote(b'\xc3\xa9'))
print(quote('a\x00b'))
