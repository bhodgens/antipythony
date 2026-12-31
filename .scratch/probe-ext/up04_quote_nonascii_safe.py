from urllib.parse import quote
print(quote('é', safe='é'))
print(quote('ü ü', safe='ü', encoding='latin-1'))
