"""Agent Bomber Arena Python SDK."""

from .server import ACTIONS, PROTOCOL_VERSION, make_server, normalize, run, verify_signature
from .tactics import DIRS, Board, manhattan

__all__ = ["run", "make_server", "normalize", "verify_signature", "Board", "DIRS", "manhattan", "ACTIONS", "PROTOCOL_VERSION"]
__version__ = "1.0.0"
