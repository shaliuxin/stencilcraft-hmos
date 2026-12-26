#!/usr/bin/env bash
# 受控挂起定位实验（2026-12-24，用户授权「放下手 60 秒」窗口内执行）
#
# 目的：区分三问题根因的三个候选——
#   A) WM 不把指针事件路由给本窗口（touch 回调根本不触发）
#   B) 触摸回调触发但 Rust 渲染/输入循环会话中途挂起（inputs/frame 停摆）
#   C) 循环在跑但 present 不上屏（屏幕冻结）
#
# 判读矩阵（hilog 时间戳 vs 注入时间戳）：
#   touch n= 增长？      否 → A（WM 路由/焦点）
#   hb inputs= 增长？     touch 有而 inputs 无 → B1（bridge→ArkTS→NAPI→mpsc 断）
#   hb frame= 增长？      inputs 有而 frame 无 → B2（渲染线程卡死在 egui/wgpu）
#   全部增长但屏幕冻结？   → C（surface/present）
#
# 用法：bash scripts/probe_hang.sh   （需先完成安装；设备空闲，人手勿碰）
set -u
HDC="${HDC:-C:/Users/mingh/AppData/Local/OpenHarmony/Sdk/26.0.0/toolchains/hdc.exe}"
BUNDLE="cn.shaliuxin.stencilcraft"
OUT="${OUT:-C:/Users/mingh/WorkBuddy/2026-12-23-13-44-41/probe_hang}"
mkdir -p "$OUT"
TS() { date +%H:%M:%S.%3N; }

echo "== [$TS] 0) 冷启动 =="
"$HDC" shell "aa force-stop $BUNDLE" >/dev/null 2>&1
sleep 1
"$HDC" shell "hilog -r" >/dev/null 2>&1   # 清 hilog 缓冲
"$HDC" shell "aa start -a EntryAbility -b $BUNDLE" >/dev/null 2>&1
sleep 6
"$HDC" shell "snapshot_display -f /data/local/tmp/ph_base0.jpeg" >/dev/null 2>&1
pid0=$("$HDC" shell "pidof $BUNDLE" | tr -d '\r')
echo "cold start pid=$pid0"

# 坐标：默认用 2026-12-24 新进程标定值（窗口左缘≈160）。若 base0 截图显示窗口移位，改这里。
EDIT_XY="${EDIT_XY:-270 195}"      # 菜单栏「编辑」头
PEN_XY="${PEN_XY:-174 477}"        # 钢笔工具按钮
CANVAS_FROM="${CANVAS_FROM:-700 500}"
CANVAS_TO="${CANVAS_TO:-1100 850}"
echo "== 1) 编辑头点击 x6（$EDIT_XY），每次截屏 =="
for i in $(seq 1 6); do
  echo "[$TS] click edit$i"
  "$HDC" shell "uitest uiInput click $EDIT_XY" >/dev/null 2>&1
  sleep 0.7
  "$HDC" shell "snapshot_display -f /data/local/tmp/ph_edit$i.jpeg" >/dev/null 2>&1
done

echo "== [$TS] 2) 钢笔点击 x10（$PEN_XY）=="
for i in $(seq 1 10); do
  echo "[$TS] click pen$i"
  "$HDC" shell "uitest uiInput click $PEN_XY" >/dev/null 2>&1
  sleep 0.5
done
sleep 1
"$HDC" shell "snapshot_display -f /data/local/tmp/ph_pen10.jpeg" >/dev/null 2>&1

echo "== [$TS] 3) 画布拖拽 x3（$CANVAS_FROM -> $CANVAS_TO）=="
for i in 1 2 3; do
  echo "[$TS] drag$i"
  "$HDC" shell "uitest uiInput drag $CANVAS_FROM $CANVAS_TO 500" >/dev/null 2>&1
  sleep 0.8
done
sleep 1
"$HDC" shell "snapshot_display -f /data/local/tmp/ph_draw3.jpeg" >/dev/null 2>&1

echo "== [$TS] 4) 爆发点击 x30（快速连点编辑头，测会话中途停摆）=="
t_burst0=$(TS)
for i in $(seq 1 30); do
  "$HDC" shell "uitest uiInput click $EDIT_XY" >/dev/null 2>&1
done
t_burst1=$(TS)
echo "burst 30 clicks: $t_burst0 -> $t_burst1"
sleep 2
"$HDC" shell "snapshot_display -f /data/local/tmp/ph_burst.jpeg" >/dev/null 2>&1

echo "== [$TS] 5) 停摆后探针：再点 5 次，看计数器是否还在走 =="
for i in $(seq 1 5); do
  "$HDC" shell "uitest uiInput click $EDIT_XY" >/dev/null 2>&1
  sleep 0.4
done
sleep 1
"$HDC" shell "snapshot_display -f /data/local/tmp/ph_after.jpeg" >/dev/null 2>&1

pid1=$("$HDC" shell "pidof $BUNDLE" | tr -d '\r')
echo "== [$TS] 6) pid 前后对比: before=$pid0 after=$pid1"

echo "== [$TS] 7) 导出 hilog（含探针行）=="
"$HDC" shell "hilog -x" > "$OUT/hilog_dump.txt" 2>&1
grep -cE "stencilcraft hb (frame|inputs)|touch n=" "$OUT/hilog_dump.txt" > "$OUT/probe_lines.txt" || true
grep -E "stencilcraft hb|touch n=|dropping non-finger|PANICKED" "$OUT/hilog_dump.txt" | tail -40 > "$OUT/probe_tail.txt" || true

echo "== [$TS] 8) 接收截图到 $OUT（Git Bash recv 路径坑 → 用 PowerShell 工具收，见移植报告）=="
echo "设备端文件: /data/local/tmp/ph_*.jpeg"
echo "DONE"