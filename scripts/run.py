#!/usr/bin/env python3
"""脚本单入口：python3 scripts/run.py <release|testing> <command> [args...]"""
import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from finder_rust_tools import bundle, checks, dmg  # noqa: E402


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    groups = parser.add_subparsers(dest="group", required=True)

    release = groups.add_parser("release", help="本地构建与 DMG 打包")
    release_commands = release.add_subparsers(dest="command", required=True)

    build_cmd = release_commands.add_parser("build", help="编译桥接程序并构建 finder-desktop 可执行文件")
    build_cmd.add_argument("--debug", action="store_true")

    release_commands.add_parser("package", help="编译桥接程序并用 cargo-packager 生成 Finder-Rust.app 与 DMG")

    release_commands.add_parser("helpers", help="只编译 Swift 桥接程序到 app/resources/bridges")

    create = release_commands.add_parser("create-dmg", help="创建 DMG")
    create.add_argument("source")
    create.add_argument("output")

    testing = groups.add_parser("testing", help="本地检查与完整验证")
    testing_commands = testing.add_subparsers(dest="command", required=True)
    run_tests = testing_commands.add_parser("run", help="运行全部检查")
    run_tests.add_argument("--quick", action="store_true", help="只跑依赖方向、版本、译文完整性和脚本单元测试")

    args = parser.parse_args(argv)
    if args.group == "release":
        if args.command == "build":
            return bundle.build_app(args.debug)
        if args.command == "package":
            return bundle.package_app()
        if args.command == "helpers":
            bundle.build_helpers()
            return 0
        if args.command == "create-dmg":
            return dmg.create_dmg(args.source, args.output)
    if args.group == "testing":
        return checks.run_checks(quick=args.quick)
    return 1


if __name__ == "__main__":
    sys.exit(main())
