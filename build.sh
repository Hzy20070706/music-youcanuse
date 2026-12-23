#!/bin/bash
# 陶音：在你的 Mac 上编译，生成 陶音.app
# 用法：在“终端”里运行  bash build.sh
# 这个脚本不安装任何东西，也不需要管理员密码，只会在本文件夹里生成文件。
set -euo pipefail
cd "$(dirname "$0")"

# 1. 检查需要的工具，缺了就说明怎么装，然后退出
if [ "$(uname)" != "Darwin" ]; then
  echo "请在 Mac 上运行。"; exit 1
fi
if ! xcode-select -p >/dev/null 2>&1; then
  echo "缺少 Xcode 命令行工具。请先运行：xcode-select --install"; exit 1
fi
if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
  . "$HOME/.cargo/env"
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "缺少 Rust。请按 https://www.rust-lang.org/zh-CN/tools/install 的说明安装，再运行一次。"; exit 1
fi
HAVE="$(rustc --version | awk '{print $2}')"
MINOR="$(echo "$HAVE" | cut -d. -f2)"
if [ "$(echo "$HAVE" | cut -d. -f1)" -eq 1 ] && [ "$MINOR" -lt 95 ]; then
  echo "Rust 版本太旧（现在是 ${HAVE}，需要 1.95 或更新）。请先运行：rustup update stable"; exit 1
fi

# 2. 编译。第一次会从 crates.io 下载依赖的源码，需要联网
export MACOSX_DEPLOYMENT_TARGET=12.0
echo "开始编译，第一次要等几分钟……"
if ! cargo build --release --locked --target-dir target -p taoyin --features custom-protocol; then
  echo
  echo "编译没有成功。请把上面最后二十行左右发给 Claude。原来做好的陶音.app 没有动。"; exit 1
fi

# 3. 装成 .app
APP="陶音.app"
# 先退出正在运行的旧版，免得新旧混在一起
osascript -e 'if application id "local.taoyin.player" is running then tell application id "local.taoyin.player" to quit' >/dev/null 2>&1 || true
# 先在旁边装好、签好名，都成了再换掉旧的
NEW="target/new/$APP"
rm -rf "$NEW"
mkdir -p "$NEW/Contents/MacOS" "$NEW/Contents/Resources"
cp target/release/taoyin "$NEW/Contents/MacOS/taoyin"
cat app/icons/icon.icns > "$NEW/Contents/Resources/icon.icns"
cat app/Info.plist > "$NEW/Contents/Info.plist"

# 4. 本机签名（不是开发者证书，只在你自己的 Mac 上有效）
codesign --force --sign - "$NEW"
rm -rf "./$APP"
mv "$NEW" "./$APP"

echo "做好了：${PWD}/${APP}"
echo "双击就能打开；想长期用，把它拖进“应用程序”文件夹。"
