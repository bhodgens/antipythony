from urllib.parse import urljoin
print(urljoin('http://a.com', 'x'))
print(urljoin('http://a.com/', ''))
print(urljoin('', 'rel'))
print(urljoin('http://a.com/p?q#f', 'x?y#z'))
