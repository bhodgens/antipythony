import re
print(re.findall(r'(?<=-)\d+', 'x-1 y-22 z 333'))
print(re.search(r'(?<=ab)c', 'abc').group())
print(re.search(r'(?<!ab)c', 'xxc').group())
print(re.search(r'(?<=ab)c', 'xxc'))
