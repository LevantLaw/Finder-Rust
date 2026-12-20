from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = REPO_ROOT / "scripts"


def desktop_app_dir() -> Path:
    return REPO_ROOT / "app"
