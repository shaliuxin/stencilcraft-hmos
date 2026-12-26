# AGENTS.md — StencilCraft HarmonyOS 移植

本工程按工作区《craft-鸿蒙移植通用检查清单.md》执行；任何改动前先读对应铁律章节。

## 关键文件

- `native/rust/src/lib.rs` — `ac_*` N-API 导出、数据路径（`STENCILCRAFT_CONFIG_DIR`）、
  语言环境变量、`rfd` picker hook、剪贴板通知、`EGUI_CTX` 重绘唤醒
- `native/rust/src/render.rs` — wgpu GLES surface、egui `raw_input_hook`/`logic`/`ui` 驱动、
  关窗 `ViewportEvent::Close` 注入与 `CancelClose`/`Close` 观察、`on_exit`
- `native/rust/src/runtime.rs` — headless `embed::install` 与 `EventClipboard` / `feed_paste`
- `native/rust/src/input.rs` — ArkTS 输入 JSON → egui `Event`（触摸、物理键、IME、主题）
- `native/rust/build.rs` — `STENCILCRAFT_BUILT_VERSION` 与 `craft_i18n.rs` 目录表
- `native/rust/src/upstream/` 与 `upstream_root.rs` — 上游源码同步副本，由
  `scripts/sync_upstream.py` 生成，**不要手改**
- `entry/src/main/ets/entryability/EntryAbility.ets` — `windowWillClose` 无条件拦截
- `entry/src/main/ets/pages/Index.ets` — `receive` 分发、IME 锚点、文件选择器、剪贴板
- `entry/src/main/cpp/bridge.cpp` — N-API 桥，`NotifyRust` 原样透传 JSON
- `scripts/verify_hap.py` — HAP 静态校验（bundle、版本、双 ABI ELF、图标 md5、页面）

## 不要做

- 不要改 `bundleName`、不加应用显示名后缀、不自创图标（必须用上游原版 md5）。
- 不要用合成点击替代真机交互验收；不要反向推断关窗脏状态；不要在 Rust 侧替引擎发
  `ViewportCommand::Close`。
- 不要直接修改 `native/rust/src/upstream/` 或 `upstream_root.rs`，应改 `scripts/sync_upstream.py`
  并重跑同步。
- 不要提交 `signing/` 与 `build-profile.json5`（含本地调试密钥材料）。
- Windows 上交叉编译 C 依赖只能用 NDK 的 PE 版 `clang.exe` / `llvm-ar.exe`，绝不用
  `<triple>-clang` shell 脚本；CMake 必须带 `native/ohos-toolchain.cmake`。
- hvigor 打包的 `DEVECO_SDK_HOME` 必须是 Windows 形式路径，DevEco JBR `bin` 必须在 PATH 中。

> 出处（MLA）：「§47. 应用图标」「§49. 已签名 HAP 交付」「50. ⭐ 交付前全量测试铁律」
> 「§71. hvigor 打包环境三件套」「Windows 交叉编译 C 铁律」，
> *craft-鸿蒙移植通用检查清单.md* 与用户级长期约定，本地工作区
> `C:/Users/mingh/WorkBuddy/2026-11-01-23-18-01/`，2026 年 11 月—12 月。
