import textwrap
s = 'hello   world  with\tmultiple   spaces'
print(textwrap.wrap(s, width=10))
print(textwrap.wrap(s, width=10, drop_whitespace=False))
print(textwrap.wrap(s, width=10, replace_whitespace=False))
