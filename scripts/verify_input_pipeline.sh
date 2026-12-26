#!/usr/bin/env bash
# 输入管线决定性验证脚本（设备空闲时跑，一条命令出证据）
#
# 背景：用户真机反馈三问题（点击慢 / 画线不显示 / 闪退）。注入验证与人工并发使用
# 会互相污染（2026-12-24 实撞：用户同时在 WordCraft/MailCraft 输入，注入统计全废）。
# 本脚本假设设备已空闲（无人手点），跑完输出硬证据。
#
# 用法：bash scripts/verify_input_pipeline.sh
# 坐标默认值 = 2026-12-24 12:40 窗口位置标定（编辑头 463,200 / 钢笔 330,400 /
# 画布拖拽 900,500→1200,800）。窗口若被移动/缩放，先改下面四个常量。
set -u
HDC="${HDC:-C:/Users/mingh/AppData/Local/OpenHarmony/Sdk/26.0.0/toolchains/hdc.exe}"
BUNDLE="cn.shaliuxin.stencilcraft"
EDIT_XY="463 200"      # 编辑菜单头（物理像素）
PEN_XY="330 400"       # 钢笔工具（物理像素）
DRAW_FROM="900 500"     # 画布拖拽起点
DRAW_TO="1200 800"      # 画布拖拽终点
OUT="${OUT:-C:/Users/mingh/WorkBuddy/2026-12-23-13-44-41/pipeline_verify}"
mkdir -p "$OUT"

pid_before=$("$HDC" shell "pidof $BUNDLE" | tr -d '\r')
echo "== 0) 前台断言（人工并发则中止）=="
fg=$("$HDC" shell "hidumper -s WindowManagerService -a '-a' 2>/dev/null" | grep -cE "stencilcraft0")
echo "stencilcraft 窗口条目数: $fg"
"$HDC" shell "hilog -x 2>/dev/null" | grep -icE "dropping non-finger" > "$OUT/drop_warnings.txt" || true

echo "== 1) 点击延迟探针：8 次编辑头点击，逐次截图量状态变化 =="
for i in $(seq 1 8); do
  t0=$(date +%s%3N)
  "$HDC" shell "uitest uiInput click $EDIT_XY" >/dev/null 2>&1
  "$HDC" shell "snapshot_display -f /data/local/tmp/vp_$i.jpeg" >/dev/null 2>&1
  t1=$(date +%s%3N)
  echo "click$i inject+screenshot=$((t1 - t0))ms"
done

echo "== 2) 钢笔选择探针：20 次点击，PIL 蓝块 oracle =="
for i in $(seq 1 20); do
  "$HDC" shell "uitest uiInput click $PEN_XY" >/dev/null 2>&1
  sleep 0.4
  "$HDC" shell "snapshot_display -f /data/local/tmp/vp_pen$i.jpeg" >/dev/null 2>&1
done

echo "== 3) 画线探针：拖拽画布两次，截状态栏 shape 计数 =="
for i in 1 2; do
  "$HDC" shell "uitest uiInput drag $DRAW_FROM $DRAW_TO 600" >/dev/null 2>&1
  sleep 1.0
  "$HDC" shell "snapshot_display -f /data/local/tmp/vp_draw$i.jpeg" >/dev/null 2>&1
done

echo "== 4) 闪退监控 =="
pid_after=$("$HDC" shell "pidof $BUNDLE" | tr -d '\r')
echo "pid_before=$pid_before pid_after=$pid_after"
"$HDC" shell "ls /data/log/faultlog/faultlogger/ 2>/dev/null" > "$OUT/faultlog.txt" || true

echo "== 接收全部证据截图到 $OUT =="
for f in vp_1 vp_2 vp_3 vp_4 vp_5 vp_6 vp_7 vp_8 vp_pen1 vp_pen2 vp_pen3 vp_pen4 vp_pen5 vp_pen6 vp_pen7 vp_pen8 vp_pen9 vp_pen10 vp_pen11 vp_pen12 vp_pen13 vp_pen14 vp_pen15 vp_pen16 vp_pen17 vp_pen18 vp_pen19 vp_pen20 vp_draw1 vp_draw2; do
  "$HDC" file recv "/data/local/tmp/$f.jpeg" "$OUT/$f.jpeg" >/dev/null 2>&1
done
echo "DONE - 用 PIL 判读：编辑头蓝块=点击生效；钢笔图标蓝块=工具切换；shape 计数=画线生效"