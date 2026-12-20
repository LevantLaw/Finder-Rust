"""本地构建：编译 Swift 桥接程序，再构建 finder-desktop 可执行文件。"""
import subprocess
from pathlib import Path

from .paths import REPO_ROOT, desktop_app_dir

HELPERS = {
    "ShellBridge": "ShellBridge.swift",
    "DeliveryMenuBar": "DeliveryMenuBar.swift",
}


def helper_sources_dir() -> Path:
    return REPO_ROOT / "bridges" / "macos"


def helpers_output_dir() -> Path:
    return desktop_app_dir() / "resources" / "bridges"


def build_helpers(run=subprocess.run) -> Path:
    output = helpers_output_dir()
    output.mkdir(parents=True, exist_ok=True)
    for name, source in HELPERS.items():
        command = [
            "swiftc",
            "-O",
            "-parse-as-library",
            str(helper_sources_dir() / source),
            "-o",
            str(output / name),
        ]
        print(f"$ {' '.join(command)}", flush=True)
        result = run(command)
        if result.returncode != 0:
            raise SystemExit(f"编译 {name} 失败")
    return output


def build_app(debug: bool = False, run=subprocess.run):
    build_helpers(run=run)
    command = ["cargo", "build", "-p", "finder-desktop"]
    if not debug:
        command.append("--release")
    print(f"$ {' '.join(command)}  ({REPO_ROOT})", flush=True)
    result = run(command, cwd=REPO_ROOT)
    if result.returncode != 0:
        return result.returncode
    profile = "debug" if debug else "release"
    print(f"已生成: {REPO_ROOT / 'target' / profile / 'finder-desktop'}")
    return 0


def package_app(run=subprocess.run):
    build_helpers(run=run)
    command = ["cargo", "packager", "--release", "-p", "finder-desktop", "--formats", "app,dmg"]
    print(f"$ {' '.join(command)}  ({REPO_ROOT})", flush=True)
    result = run(command, cwd=REPO_ROOT)
    if result.returncode != 0:
        return result.returncode
    print(f"已生成: {REPO_ROOT / 'target' / 'release' / 'Finder-Rust.app'}")
    return 0
