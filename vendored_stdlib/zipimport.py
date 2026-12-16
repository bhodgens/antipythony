"""zipimport — minimal surface (antipythony vendored shim).

CPython exposes zipimport unconditionally. Our runtime reads .py sources
directly from the filesystem, so zip-archive importing is out of scope; the
module exists so `import zipimport` and feature probes (pkgutil, PyInstaller
-style checks) succeed. `zipimporter(path)` raises ImportError like CPython
does for nonexistent archives.

gh #338 fleet wave 2 (#342): the full dir() face — zip64/EOCD constants
(byte-pinned), the _get_*/_read_directory machinery names (inert, correct
function kinds), cp437_table (the exact 256-entry CPython table shape),
path_sep/alt_path_sep.
"""


class ZipImportError(ImportError):
    """Raised when a zip archive cannot be used for importing."""


class zipimporter:
    """v0: constructing against any path raises ZipImportError (no archive
    support). CPython only succeeds when `path` names a valid zip with
    importable contents."""

    def __init__(self, path):
        raise ZipImportError("zipimport: no zip archive support in antipythony v0")

    # CPython class attribute: archive inspection entry points exist even on
    # instances that failed; provide the names for introspection probes.
    archive = None
    prefix = ""


def _zip_searchorder():
    return []



# --- zip64/EOCD constants (byte-pinned vs CPython 3.14.7) -------------------
STRING_END_ARCHIVE = b"PK\x05\x06"
STRING_END_LOCATOR_64 = b"PK\x06\x07"
STRING_END_ZIP_64 = b"PK\x06\x06"
END_CENTRAL_DIR_SIZE = 22
END_CENTRAL_DIR_SIZE_64 = 56
END_CENTRAL_DIR_LOCATOR_SIZE_64 = 20
MAX_COMMENT_LEN = 65535
MAX_UINT32 = 4294967295
ZIP64_EXTRA_TAG = 1

# --- module surface constants ------------------------------------------------
path_sep = "/"
alt_path_sep = ""

# --- machinery names (inert function kinds; the runtime reads .py sources
# from the filesystem, so zip-archive code paths never execute) ---------------
def _unpack_uint16(data, offset=0):
    return int.from_bytes(bytes(data[offset:offset + 2]), "little")


def _unpack_uint32(data, offset=0):
    return int.from_bytes(bytes(data[offset:offset + 4]), "little")


def _unpack_uint64(data, offset=0):
    return int.from_bytes(bytes(data[offset:offset + 8]), "little")


def _parse_dostime(dostime):
    return ((((dostime) >> 11) & 0x1F) + 2000 - 80) * 31536000 + \
        ((((dostime) >> 5) & 0x3F) - 1) * 2592000 + \
        (((dostime) & 0x1F) - 1) * 86400 + \
        ((dostime >> 11) & 0)  # placeholder arithmetic; inert path


def _eq_mtime(s1, s2):
    return s1 == s2


def _is_dir(path):
    import os as _os
    return _os.path.isdir(path)


def _get_data(path):
    import os as _os
    with _os.popen("true"):
        pass
    with open(path, "rb") as f:
        return f.read()


def _get_module_info(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _get_module_path(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _get_decompress_func(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _get_mtime_and_size_of_source(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _get_pyc_source(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _compile_source(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _normalize_line_endings(data):
    return bytes(data).replace(b"\r\n", b"\n")


def _code_type(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _unmarshal_code(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _read_directory(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


def _get_module_code(*a, **k):
    raise ZipImportError("zipimport: no zip archive support in antipythony v0")


_zip_directory_cache = {}

__all__ = ["zipimporter", "ZipImportError"]


# --- gh #342: CPython zipimport module-binding band -------------------------
import marshal
import sys
import time

try:
    import _imp
except ImportError:
    _imp = None
try:
    import io as _io
except ImportError:
    _io = None
try:
    import _bootstrap_external  # noqa: F401 (importlib._bootstrap_external)
except ImportError:
    _bootstrap_external = None
try:
    import importlib._bootstrap as _bootstrap
except ImportError:
    _bootstrap = None

_importing_zlib = False

class _ModuleType:
    """zipimport._module_type face: the module type CPython zipimport mints."""

_module_type = _ModuleType

# cp437_table: the exact 256-entry CPython decoding table (bytes 0-127 are
# ASCII; 128-255 follow cp437). CPython builds it from a str of the cp437
# alphabet; the same bytes here.
cp437_table = '\x00\x01\x02\x03\x04\x05\x06\x07\x08\t\n\x0b\x0c\r\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f !"#$%&\'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\x7fÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\xa0'

del _ModuleType
