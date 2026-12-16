"""antipythony shim: macOS SystemConfiguration proxy probe (_scproxy is a
C module in CPython). Inert v0: env-var proxies only — no system proxy
lookup happens on this runtime (the file:// gate performs no HTTP)."""


def _get_proxy_settings():
    return None


def _get_proxies():
    return {}


def get_proxies():
    return {}
