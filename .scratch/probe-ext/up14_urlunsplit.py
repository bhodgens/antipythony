from urllib.parse import urlunsplit, urlsplit
print(urlunsplit(('http', 'example.com', '/p', 'q=1', 'f')))
print(urlunsplit(urlsplit('https://a.b/c?d#e')))
print(urlunsplit(('', '', 'p', '', '')))
