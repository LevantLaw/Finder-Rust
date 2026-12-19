"""创建 DMG，仅在磁盘映像服务忙时重试。"""
import subprocess
import sys
import time


def create_dmg(source: str, output: str, run=subprocess.run, sleep=time.sleep) -> int:
    command = [
        "hdiutil",
        "create",
        "-volname",
        "Finder-Rust",
        "-srcfolder",
        str(source),
        "-ov",
        "-format",
        "UDZO",
        "-imagekey",
        "zlib-level=9",
        str(output),
    ]
    for attempt in range(3):
        result = run(command, capture_output=True, text=True)
        sys.stdout.write(result.stdout)
        sys.stderr.write(result.stderr)
        busy = "resource busy" in (result.stdout + result.stderr).lower()
        if result.returncode == 0 or not busy or attempt == 2:
            return result.returncode
        delay = 3 * (attempt + 1)
        print(
            f"Disk-image service busy; retrying in {delay}s ({attempt + 2}/3).",
            file=sys.stderr,
            flush=True,
        )
        sleep(delay)
    return 1
