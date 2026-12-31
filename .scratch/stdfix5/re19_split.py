import re
print(re.split(r'\s+', 'a b  c   d'))
print(re.split(',', 'a,b,,c'))
print(re.split(r'(\d)', 'a1b2c'))
print(re.split(r'x*', 'abc'))
print(re.split(r'\s+', '  lead trail  '))
