import re
print(re.search('hello', 'say HELLO there', re.I).group())
print(re.search('hello', 'say HELLO there'))
print(re.findall(r'(?i)abc', 'ABC abc Abc'))
