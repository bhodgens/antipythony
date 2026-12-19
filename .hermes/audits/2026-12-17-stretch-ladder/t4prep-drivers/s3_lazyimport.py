import anyio, anyio.abc
x = anyio.abc.ObjectReceiveStream
from anyio import create_task_group
print('S3 OK', x)
