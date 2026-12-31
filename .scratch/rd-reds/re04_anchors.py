import re
print(re.findall(r'^\w+', 'one two\nthree four'))
print(re.findall(r'\w+$', 'one two\nthree four'))
print(re.search(r'\Aab', 'abab').group())
print(re.findall(r'\bcat\b', 'cat catalog concat cat.'))
print(re.search(r'a\Z', 'xxa') is not None)
