from urllib.parse import quote
print(quote('hello world'))
print(quote('a/b?c=d&e=f'))
print(quote(''))
print(quote('abc123'))
