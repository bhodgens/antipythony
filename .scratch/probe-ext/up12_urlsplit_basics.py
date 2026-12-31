from urllib.parse import urlsplit
r = urlsplit('https://user:pass@example.com:8080/path/q?a=b#frag')
print(r.scheme, r.netloc, r.path, r.query, r.fragment)
print(r.username, r.password, r.hostname, r.port)
