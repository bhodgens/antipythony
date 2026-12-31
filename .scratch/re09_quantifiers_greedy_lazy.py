import re
print(re.search('a+', 'caaat').group())
print(re.search('a+?', 'caaat').group())
print(re.findall('<.+>', '<a><b>'))
print(re.findall('<.+?>', '<a><b>'))
print(re.search('a{2,3}', 'aaaa').group())
print(re.search('a{2,3}?', 'aaaa').group())
print(re.search(r'\d{3}', 'ab1234cd').group())
print(re.search('colou?r', 'color colour').group(0))
