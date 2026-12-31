import re
print(re.findall(r'\w+(?=\s)', 'one two three'))
print(re.search(r'foo(?=bar)', 'foobar').group())
print(re.search(r'foo(?!bar)', 'foobaz') is not None)
print(re.search(r'foo(?!bar)', 'foobar'))
