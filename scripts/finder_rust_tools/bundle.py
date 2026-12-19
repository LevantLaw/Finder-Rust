"""本地打包：编译 Swift 桥接程序，再调用 Tauri 构建 Finder-Rust.app。"""
import subprocess
from pathlib import Path

from .paths import REPO_ROOT, tauri_dir

HELPERS = {
    "ShellBridge": "ShellBridge.swift",
    "DeliveryMenuBar": "DeliveryMenuBar.swift",
}


def helper_sources_dir() -> Path:
    return REPO_ROOT / "bridges" / "macos"


def helpers_output_dir() -> Path:
    return tauri_dir() / "resources" / "bridges"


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


def find_app_bundle(debug: bool) -> Path:
    profile = "debug" if debug else "release"
    for target in (REPO_ROOT / "target", tauri_dir() / "target"):
        bundle_dir = target / profile / "bundle" / "macos"
        if bundle_dir.is_dir():
            bundles = sorted(bundle_dir.glob("*.app"))
            if bundles:
                return bundles[0]
    raise SystemExit("未找到构建出的 .app")


def build_app(debug: bool = False, run=subprocess.run):
    build_helpers(run=run)
    command = ["cargo", "tauri", "build", "--bundles", "app"]
    if debug:
        command.append("--debug")
    print(f"$ {' '.join(command)}  ({REPO_ROOT / 'apps'})", flush=True)
    result = run(command, cwd=REPO_ROOT / "apps")
    if result.returncode != 0:
        return result.returncode
    app = find_app_bundle(debug)
    print(f"已生成: {app}")
    return 0
