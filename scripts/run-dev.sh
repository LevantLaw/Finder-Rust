#!/bin/sh
# 本地开发运行：构建后用固定的本地签名身份签名，避免每次重编译都被系统当成新应用。
set -e
cd "$(dirname "$0")/.."
cargo build -p finder-desktop "$@"
codesign --force --sign "FinderRust Local Signing" target/debug/finder-desktop
exec target/debug/finder-desktop
