# Security notes

OPEN DOOM can execute shell commands and write files when the user approves an agent action. Treat model output as untrusted. Review commands before granting persistent permissions, and prefer one-time approval. Persistent permissions are stored in `~/.local/share/OpenDOOM/permissions.txt`; remove individual entries manually when no longer needed.

API keys are configuration secrets. Keep the OpenDOOM data directory private and do not commit `config.json`, chat history, or memory files. Unix state files written by version 3.0.0's persistence helper are created with mode 0600.

Do not expose local inference/API ports to untrusted networks. The default local services should bind to loopback.
