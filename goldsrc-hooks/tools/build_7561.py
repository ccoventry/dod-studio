"""The pre-Anniversary 2017 build (Half-Life build 7561, exe of Jul 7 2017).

No install here has it, so the verify scripts check its table entries against
DLLs a tester sends: a folder holding its `hw.dll`, `GameUI.dll`, `vgui2.dll`
and `FileSystem_Stdio.dll`, either side by side or laid out as an install
(`valve/cl_dlls/GameUI.dll`). Name it with `--build-7561 <folder>` or the
`DODSTUDIO_BUILD_7561` environment variable; without either, a script checks
the installs it always checks and says it skipped this one, so CI and the
owner's runs pass as before.
"""

import os
import sys
from pathlib import Path

FLAG = "--build-7561"
ENV = "DODSTUDIO_BUILD_7561"
NAME = "pre-Anniversary 2017 (7561)"

# Where an install keeps a DLL that isn't beside hl.exe.
_SUBFOLDERS = {
    "gameui.dll": ("valve", "cl_dlls"),
    "client.dll": ("dod", "cl_dlls"),
}


def take(argv=None):
    """Removes `--build-7561 <folder>` from `argv` (`sys.argv` by default) and
    returns the folder, else the environment variable's, else None."""
    argv = sys.argv if argv is None else argv
    folder = None
    if FLAG in argv:
        at = argv.index(FLAG)
        if at + 1 >= len(argv):
            raise SystemExit(f"{FLAG} needs a folder")
        folder = argv[at + 1]
        del argv[at:at + 2]
    folder = folder or os.environ.get(ENV)
    if not folder:
        return None
    path = Path(folder)
    if not path.is_dir():
        raise SystemExit(f"{FLAG}: no folder at {path}")
    return path


def dll(folder, name):
    """`name` in `folder`, beside the others or where an install keeps it."""
    flat = Path(folder) / name
    if flat.is_file():
        return flat
    sub = _SUBFOLDERS.get(name.lower())
    return Path(folder).joinpath(*sub, name) if sub else flat


def has(folder, name):
    return dll(folder, name).is_file()


def skipped():
    print(f"\n{NAME}: skipped -- no {FLAG} <folder> or {ENV} given")
