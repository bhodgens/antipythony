import re
m = re.search(r'(\d+)-(\d+)', 'range 10-20 end')
print(m.group(0))
print(m.group(1), m.group(2))
print(m.groups())
print(m.span(1))
print(m.start(2), m.end(2))
