"""本地检查：依赖方向、本地化、脚本单元测试，以及完整的 Rust/前端验证。"""
import subprocess
import sys

from .paths import REPO_ROOT, SCRIPTS_DIR, desktop_dir


def _steps(quick: bool):
    steps = [
        (["node", str(SCRIPTS_DIR / "check-deps.mjs")], REPO_ROOT),
        (["node", str(SCRIPTS_DIR / "check-version.mjs")], REPO_ROOT),
        (["node", str(SCRIPTS_DIR / "check-locales.mjs")], REPO_ROOT),
        ([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-t", "."], SCRIPTS_DIR),
    ]
    if quick:
        return steps
    steps += [
        (["cargo", "fmt", "--all", "--", "--check"], REPO_ROOT),
        (["cargo", "clippy", "--workspace", "--all-targets", "--offline", "--", "-D", "warnings"], REPO_ROOT),
        (["cargo", "test", "--workspace", "--offline"], REPO_ROOT),
        (["pnpm", "check"], desktop_dir()),
        (["pnpm", "test"], desktop_dir()),
        (["pnpm", "build"], desktop_dir()),
    ]
    return steps


def run_checks(quick: bool = False, run=subprocess.run) -> int:
    for command, cwd in _steps(quick):
        print(f"$ {' '.join(command)}  ({cwd})", flush=True)
        result = run(command, cwd=cwd)
        if result.returncode != 0:
            return result.returncode
    return 0
