from urllib.parse import unquote
print(unquote('%FF', errors='replace'))
print(unquote('%FF', errors='ignore'))
print(unquote('%E9', encoding='latin-1'))
print(unquote('%80abc', errors='strict'))
