from urllib.parse import urlsplit
print(urlsplit('mailto:user@example.com'))
print(urlsplit('//host/path'))
print(urlsplit('relative/path'))
print(urlsplit('http://[::1]:8080/x'))
