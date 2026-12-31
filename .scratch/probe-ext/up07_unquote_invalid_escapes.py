from urllib.parse import unquote
print(unquote('%GG'))
print(unquote('%C3'))
print(unquote('%%'))
print(unquote('%'))
print(unquote('%C3%A9%ZZ'))
