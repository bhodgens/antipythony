from urllib.parse import unquote
print(unquote('hello%20world'))
print(unquote('caf%C3%A9'))
print(unquote('%E6%97%A5%E6%9C%AC%E8%AA%9E'))
print(unquote('no%2Escapes'))
