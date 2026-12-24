"""antipythony deviation shim - compression.zstd (C-backed upstream).

gh #631 (T6 pip gate wall W4): pip's vendored urllib3 response.py does
`from compression import zstd` on Python >= 3.14 and, on success, cites
`zstd.ZstdError` in a class body (DECODER_ERROR_CLASSES). The old shim
exposed only ZstdFile/open/compress/decompress, so the import SUCCEEDED
but the attribute face AttributeError'd — the worst of both worlds (the
ImportError fallback that would set HAS_ZSTD=False never fired). This
shim now carries the oracle's import-face surface (names present,
behavior NotImplementedError) so `from compression import zstd` + the
ZstdError attribute face match CPython 3.14.7 byte-for-byte at the
import level.
"""

class ZstdError(Exception):
    """gh #631: base error for the zstd band (urllib3 DECODER_ERROR_CLASSES)."""


def _unimplemented(*args, **kwargs):
    raise NotImplementedError("zstd compression not supported by the antipythony v0 shim")


class ZstdFile:
    def __init__(self, *args, **kwargs):
        _unimplemented()

    def read(self, *a, **k):
        _unimplemented()


class ZstdCompressor:
    def __init__(self, *args, **kwargs):
        _unimplemented()


class ZstdDecompressor:
    def __init__(self, *args, **kwargs):
        _unimplemented()


class ZstdDict:
    def __init__(self, *args, **kwargs):
        _unimplemented()


class CompressionParameter:
    pass


class DecompressionParameter:
    pass


class Strategy:
    pass


class FrameInfo:
    pass


COMPRESSION_LEVEL_DEFAULT = 3


def open(*args, **kwargs):
    _unimplemented()


def compress(*args, **kwargs):
    _unimplemented()


def decompress(*args, **kwargs):
    _unimplemented()


def finalize_dict(*args, **kwargs):
    _unimplemented()


def get_frame_info(*args, **kwargs):
    _unimplemented()
