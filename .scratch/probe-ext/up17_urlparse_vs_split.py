from urllib.parse import urlparse, urlsplit
print(urlparse('http://a.com/p?q#f'))
print(urlparse('http://a.com/p?q;f'))
print(urlsplit('http://a.com/p?q;f'))
