import re
print(re.search('a.b', 'a\nb'))
print(re.search('a.b', 'a\nb', re.S).group())
print(re.findall(r'(?s)a.c', 'a\nbc'))
