"""thetadatadx: native Rust SDK for direct ThetaData market-data access."""

from .thetadatadx import *  # noqa: F401, F403
from . import thetadatadx as _ext

__doc__ = _ext.__doc__
if hasattr(_ext, "__all__"):
    __all__ = _ext.__all__


def __getattr__(name):
    """Resolve `__version__` on first read, since `importlib.metadata` is slow to import."""
    if name != "__version__":
        raise AttributeError(f"module {__name__!r} has no attribute {name!r}")

    # Read through `importlib.metadata` so the version is the one the
    # installed wheel's `METADATA` declares, driven by `Cargo.toml` via the
    # maturin build. "unknown" applies only when the distribution cannot be
    # resolved (source-tree imports without wheel metadata, stale installs):
    # a sentinel shows that at once, where a hardcoded number would drift
    # from `Cargo.toml` unnoticed.
    from importlib.metadata import PackageNotFoundError, version

    global __version__
    try:
        __version__ = version("thetadatadx-py")
    except PackageNotFoundError:
        __version__ = "unknown"
    return __version__
