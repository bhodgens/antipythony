import re
print(re.findall(r'^\w+', 'one two\nthree four', re.M))
print(re.findall(r'\w+$', 'one two\nthree four', re.M))
print(re.findall(r'(?m)^b', 'a\nb\nc'))
