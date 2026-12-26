# StencilCraft HarmonyOS 移植

上游 `storytold/stencilcraft` v0.1.0（HEAD `a211239a4af6b25a1d7ed3b62441b1802e9e5c7c`）的 HarmonyOS 移植：
ArkTS（UIAbility + XComponent + IME 锚点）+ C++ N-API 桥 + Rust 双 ABI 静态库，
复用上游 `craft-i18n` 多语言支持并提供简体/繁体中文目录。

- 包名：`cn.shaliuxin.stencilcraft`
- 应用显示名：`StencilCraft`（不加平台后缀）
- 版本：`0.1.0` / `versionCode 100`（机械映射上游版本）
- 图标：上游原版 `assets/app-icon/hicolor/256x256/apps/ai.storyteller.stencilcraft.png`，
  md5 `3c3fc3c38480a4da9b96031b5513665e`（AppScope 与 entry 两处一致）

## 目录结构

| 路径 | 作用 |
| --- | --- |
| `entry/src/main/ets/` | ArkTS 页面、IME 锚点、文件选择器、剪贴板、关窗拦截 |
| `entry/src/main/cpp/` | C++ N-API 桥 `ac_*` 与 XComponent / vsync 接线 |
| `native/eframe-ohos/` | 无 winit 的 eframe shim（egui / egui-wgpu / wgpu 最小 API） |
| `native/rust/src/` | `ac_*` NAPI 入口、输入转换、渲染循环、headless 运行时安装 |
| `native/rust/src/upstream/` | 上游 `apps/stencilcraft/src` 同步副本（零修改上游仓库） |
| `native/rust/i18n/` | 上游 `craft-i18n` 的 `zh-hans` / `zh-hant` 目录（`common.tsv` + `stencilcraft.tsv`） |
| `native/shim/` | `rfd` / `arboard` / `sys-locale` 宿主缝 shim |
| `scripts/` | 上游同步、双 ABI 构建、本地调试签名、HAP 静态校验、一键打包安装、真机冒烟 |

## 构建

```bash
bash scripts/sync_upstream.py                 # 从 ../stencilcraft-upstream 同步上游源码（如需升级）
bash scripts/build_native.sh                  # Rust 双 ABI release 静态库
# hvigor 打包需 DEVECO_SDK_HOME 为 Windows 形式路径，且 DevEco JBR bin 在 PATH 中
hvigorw assembleHap --mode module -p product=default -p buildMode=release --no-daemon
python scripts/verify_hap.py                  # 校验包内 bundle/版本/双 ABI ELF/图标/页面
bash scripts/run_on_device.sh                 # 签名覆盖法打包 + 静态校验 + hdc 安装
bash scripts/smoke_test.sh                    # 真机冒烟（hilog / 截图 / 崩溃计数）
```

`run_on_device.sh` 按检查清单 §31.5 在打包前用 `signing/build-profile.local.json5`
（DevEco 自动签名回写的真实 material 备份）覆盖根 `build-profile.json5`；
`smoke_test.sh` 按 §11 三板斧抓 `hilog`、取 `uitest screenCap` 截图并统计崩溃数。

`build_native.sh` 通过 `native/ohos-toolchain.cmake` 强制 `aws-lc-sys` 等 C 依赖使用 OHOS NDK
`clang.exe` 与 sysroot；`native/rust/build.rs` 默认把 `native/rust/i18n/` 的中文目录编入
`$OUT_DIR/craft_i18n.rs`，可通过 `CRAFT_I18N_DIR` 指定其他语言目录。
本地调试签名材料由 `scripts/make_stencilcraft_signing.sh` 生成，`signing/` 与
`build-profile.json5` 已加入 `.gitignore`，不入库。

**真机安装注意**：`make_stencilcraft_signing.sh` 产出的本地 CA profile 是
`issuer="pki_internal"`，只能通过 `SignHap` 验证打包链路，真机安装会报
`9568257 fail to verify pkcs7 file`。本工程已在 DevEco Studio 中针对
`cn.shaliuxin.stencilcraft` 完成一次自动签名（项目结构 → 签名配置 → 自动生成签名文件），
AGC 签发的 `issuer="app_gallery"` 调试 profile 位于 `~/.ohos/config/`，真实 material
备份在 `signing/build-profile.local.json5`。`run_on_device.sh` 每次打包前用该备份覆盖根
`build-profile.json5`，重跑 `hvigorw assembleHap` 后 `hdc install -r -d` 即可安装。
若换构建机或设备 UDID 变化，需重新做一次自动签名。

## 关键铁律

- 包名专属且永久不可改；应用名沿用上游原版；图标沿用上游原版，绝不自创。
- i18n 判定为 `REUSE`，复用上游 `craft-i18n`，仅补系统语言自动选择（见 `ac_init` 的
  `CRAFT_SYSTEM_LOCALE` / `LANG` 接线），不自造翻译系统。
- 关窗保存确认由上游 `StencilApp::logic → framework::close_path` 决策，宿主只观察
  `ViewportCommand::CancelClose` / `Close`，绝不自行推断 dirty。
- 编译通过 ≠ 完成：交付前必须按检查清单 §50 完成真机全量测试并如实记录未测项。

> 出处（MLA）：「§49. 已签名 HAP 交付」「50. ⭐ 交付前全量测试铁律」「§59. i18n 铁律」，
> *craft-鸿蒙移植通用检查清单.md*，本地工作区
> `C:/Users/mingh/WorkBuddy/2026-11-01-23-18-01/`，2026 年 11 月—12 月。
