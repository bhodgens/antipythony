import re
m = re.search(r'(?P<year>\d{4})-(?P<month>\d{2})', 'on 2024-07 ok')
print(m.group('year'), m.group('month'))
print(m.groupdict())
print(m['year'])
print(re.findall(r'(?P<x>\d)', 'a1b2'))
