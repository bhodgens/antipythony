from urllib.parse import quote
print(quote('a/b/c', safe=''))
print(quote('a/b/c', safe='/'))
print(quote('100% coffee', safe=' '))
print(quote('~._-'))
