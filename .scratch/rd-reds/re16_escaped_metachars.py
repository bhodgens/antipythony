import re
print(re.findall(r'\.', 'a.b.c'))
print(re.findall(r'\+\*\?', 'a+*?b'))
print(re.findall(r'[\[\]]', 'x[1] y[2]'))
print(re.findall(r'\\', r'a\b'))
print(re.search(r'\$\d+', 'price $99').group())
