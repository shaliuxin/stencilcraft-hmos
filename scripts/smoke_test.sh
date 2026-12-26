#!/usr/bin/env bash
# StencilCraft 真机冒烟（检查清单 §11 三板斧、§50 启动/UI 判据）
# 用法：bash scripts/smoke_test.sh [截图输出目录]
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
HDC="C:/Program Files/Huawei/DevEco Studio/sdk/default/openharmony/toolchains/hdc.exe"
PKG="cn.shaliuxin.stencilcraft"
OUT="${1:-.}"

echo "=== 1. 设备 ==="
"$HDC" list targets

echo "=== 2. 启动 ==="
"$HDC" shell "aa start -a EntryAbility -b $PKG" 2>&1 || true
sleep 8

echo "=== 3. 进程 ==="
"$HDC" shell "ps -ef | grep $PKG | grep -v grep" 2>&1 || true

echo "=== 4. hilog 关键行 ==="
"$HDC" shell "hilog -x" 2>/dev/null > /tmp/sc_hilog.txt || true
grep -iE "stencil|ready|first_frame|frame=|wgpu_hal::gles|CPP_CRASH|appfreeze|jscrash|EGL|native" /tmp/sc_hilog.txt | tail -80
echo "--- 崩溃计数 ---"
grep -ciE "CPP_CRASH|appfreeze|jscrash|Fatal" /tmp/sc_hilog.txt || true

echo "=== 5. 截图 ==="
"$HDC" shell "uitest screenCap -p /data/local/tmp/sc_smoke.jpeg" 2>&1 || \
  "$HDC" shell "snapshot_display -f /data/local/tmp/sc_smoke.jpeg" 2>&1 || true
MSYS_NO_PATHCONV=1 "$HDC" file recv /data/local/tmp/sc_smoke.jpeg sc_smoke.jpeg 2>&1 || true
if [[ -f sc_smoke.jpeg ]]; then
  cp -f sc_smoke.jpeg "$OUT/sc_smoke.jpeg" 2>/dev/null || true
  echo "截图: $(pwd)/sc_smoke.jpeg ($(stat -c %s sc_smoke.jpeg) B)"
else
  echo "WARN: 截图未取回"
fi

echo "=== 6. 下一步（人工/uitest） ==="
echo "菜单/按钮/输入/关窗三态需按 §50 逐项在真机验证；"
echo "可用：hdc shell uitest uiInput click <x> <y> / text <ascii> / keyEvent <code>"
echo "坐标映射见检查清单 §51.3（截图物理像素 ≠ uitest 注入坐标）。"
