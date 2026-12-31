import re
print(re.findall('[a-c]+', 'abcdcba'))
print(re.findall(r'\d+', 'a1b22c333'))
print(re.findall(r'\w+', 'hello world foo_bar'))
print(re.findall(r'\s', 'a b\tc'))
print(re.findall(r'[^ab]+', 'abcabd'))
