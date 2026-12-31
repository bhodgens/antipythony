from urllib.parse import urljoin
print(urljoin('http://a.com/p/q.html', 'r.html'))
print(urljoin('http://a.com/p/q.html', '/abs'))
print(urljoin('http://a.com/p/q.html', 'http://b.com/x'))
print(urljoin('http://a.com/p/', '../up'))
