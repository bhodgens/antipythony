from urllib.parse import unquote_plus
print(unquote_plus('a+b%20c'))
print(unquote_plus('a+b', encoding='ascii'))
