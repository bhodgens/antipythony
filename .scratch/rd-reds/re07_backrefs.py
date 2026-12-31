import re
print(re.findall(r'(\w)\1', 'aabbbc a bb'))
m = re.search(r'(?P<w>ab)\1', 'abab')
print(m.group(0))
print(re.search(r'(a)(b)\2\1', 'abba').group())
print(re.search(r'(a)(b)\2\1', 'abab'))
