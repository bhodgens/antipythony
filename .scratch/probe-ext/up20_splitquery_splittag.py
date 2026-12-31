from urllib.parse import splitquery, splittag
print(splitquery('/p?q=1'))
print(splitquery('/p'))
print(splittag('/p#frag'))
print(splittag('/p'))
