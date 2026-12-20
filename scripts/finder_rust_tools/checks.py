"""本地检查：依赖方向、版本、译文完整性、脚本单元测试，以及完整的 Rust 验证。"""
import subprocess
import sys

from .paths import REPO_ROOT, SCRIPTS_DIR


def _steps(quick: bool):
    steps = [
        (["node", str(SCRIPTS_DIR / "check-deps.mjs")], REPO_ROOT),
        (["node", str(SCRIPTS_DIR / "check-version.mjs")], REPO_ROOT),
        (["cargo", "test", "-p", "finder-desktop", "--test", "i18n", "--offline"], REPO_ROOT),
        ([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-t", "."], SCRIPTS_DIR),
    ]
    if quick:
        return steps
    steps += [
        (["cargo", "fmt", "--all", "--check"], REPO_ROOT),
        (["cargo", "clippy", "--workspace", "--all-targets", "--offline", "--", "-D", "warnings"], REPO_ROOT),
        (["cargo", "test", "--workspace", "--offline"], REPO_ROOT),
    ]
    return steps


def run_checks(quick: bool = False, run=subprocess.run) -> int:
    for command, cwd in _steps(quick):
        print(f"$ {' '.join(command)}  ({cwd})", flush=True)
        result = run(command, cwd=cwd)
        if result.returncode != 0:
            return result.returncode
    return 0
