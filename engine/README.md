# Local GGUF Models Folder

Drop any `.gguf` model files into `engine/models/` (or any subfolder inside `engine/` up to 2 levels deep).

OPEN DOOM automatically detects them in both the GUI (`Settings -> Models -> Rescan GGUF models`) and the CLI (`doom --models`).

Note: `*.gguf` files are gitignored so large models are never accidentally pushed to GitHub.
