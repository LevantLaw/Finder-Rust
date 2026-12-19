from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = REPO_ROOT / "scripts"


def desktop_dir() -> Path:
    return REPO_ROOT / "apps"


def tauri_dir() -> Path:
    return desktop_dir() / "src-tauri"
