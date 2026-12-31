import re
print(re.sub(r'(?P<y>\d{4})-(?P<m>\d{2})', r'\g<m>/\g<y>', '2024-07'))
print(re.sub(r'(\d)', r'\1\1', '123'))
