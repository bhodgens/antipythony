from unittest.mock import MagicMock
m = MagicMock()
m.foo(1)
m.foo.assert_called_with(1)
print('mock ok')
from unittest.mock import Mock, call
mk = Mock()
mk(1, x=2)
mk.assert_called_with(1, x=2)
print('mock2 ok')
