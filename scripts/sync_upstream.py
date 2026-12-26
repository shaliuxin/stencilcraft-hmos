#!/usr/bin/env python3
"""把上游 apps/stencilcraft/src 接入 OHOS 适配层（上游磁盘文件零改动）。

做法：把上游源树完整复制到 native/rust/src/upstream/，生成 upstream_root.rs 并在
lib.rs 顶层 `include!`，使上游 `crate::*` 路径保持原样（包括所有 `crate::i18n`、
`crate::framework`、`crate::panels` 等）。对带子目录的 `objects.rs` / `menus.rs`
生成 `upstream/<name>/mod.rs`，使嵌套 `mod mask;` / `pub mod native;` 正常解析。

仅四处适配层改动（全部落在复制品，上游磁盘文件一字不动）：
- 去掉 crate 级 windows_subsystem 属性与桌面 fn main()；
- APP_ICON_PNG 的 include_bytes! 改指向上游原版图标；
- framework.rs 的 install() 去掉 cc.winit_window()（OHOS 无 winit），改为
  crate::install_runtime(&cc.egui_ctx)；
- framework.rs 的 ui_fonts_for() 按需字体候选由 SystemCandidates（fontconfig 扫目录，
  OHOS 上找不到 CJK → 菜单 tofu）换为适配层 crate::runtime::OhosCjkFonts（扫 OHOS
  系统字体目录）。上游 v0.1.1 fcd5aed 起给该函数加了 on_demand(SystemCandidates)，
  install_fonts() 重装字体栈时会顶掉 install_runtime 已挂的 OhosCjkFonts 候选。

上游升级后重跑本脚本即可重新生成，不修改任何上游文件。
"""
from __future__ import annotations

import re
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UPSTREAM = ROOT.parent / "stencilcraft-upstream"
SRC = UPSTREAM / "apps" / "stencilcraft" / "src"
DST_SRC = ROOT / "native" / "rust" / "src" / "upstream"
OUT = ROOT / "native" / "rust" / "src" / "upstream_root.rs"
ICON_REL = "../../../../stencilcraft-upstream/assets/app-icon/hicolor/256x256/apps/ai.storyteller.stencilcraft.png"


def strip_desktop_main(text: str) -> str:
    """删除 `fn main() -> Result<(), String> { ... }` 及其 cfg 属性。"""
    lines = text.splitlines(keepends=True)
    start = None
    for i, line in enumerate(lines):
        if line.startswith("fn main() -> Result<(), String> {"):
            start = i
            break
    if start is None:
        return text
    while start > 0 and lines[start - 1].strip().startswith("#[cfg("):
        start -= 1
    depth = 0
    end = None
    for j in range(start, len(lines)):
        depth += lines[j].count("{") - lines[j].count("}")
        if depth == 0 and "{" in "".join(lines[start : j + 1]):
            end = j + 1
            break
    if end is None:
        raise RuntimeError("cannot locate end of upstream fn main()")
    return "".join(lines[:start]) + "".join(lines[end:])


def patch_framework_install(text: str) -> str:
    """替换依赖 winit 的 framework::install 函数体为 headless 装配。"""
    install_sig = (
        "pub fn install(\n"
        "    cc: &eframe::CreationContext<'_>,\n"
        "    frame: craft_window::policy::Decision,\n"
        ") -> Result<(), String> {"
    )
    if install_sig not in text:
        raise RuntimeError("upstream framework::install signature changed")
    marker = "/// Installs the runtime with no window system"
    i = text.index(install_sig)
    end = text.index(marker, i)
    return (
        text[:i]
        + "pub fn install(\n"
        + "    cc: &eframe::CreationContext<'_>,\n"
        + "    _frame: craft_window::policy::Decision,\n"
        + ") -> Result<(), String> {\n"
        + "    crate::install_runtime(&cc.egui_ctx)\n"
        + "}\n\n"
        + text[end:]
    )


def patch_framework_fonts(text: str) -> str:
    """按需字体候选换为 OHOS 适配层实现（SystemCandidates 在 OHOS 扫不到 CJK）。"""
    old = "let fonts = fonts.on_demand(Arc::new(craft_ui::fonts::SystemCandidates));"
    new = "let fonts = fonts.on_demand(Arc::new(crate::runtime::OhosCjkFonts));"
    if old not in text:
        raise RuntimeError("upstream ui_fonts_for on_demand(SystemCandidates) line changed")
    return text.replace(old, new)


def main() -> None:
    # 增量覆盖而非整目录删除（避免触发安全删除闸门；上游升级时覆盖同名文件即可）。
    DST_SRC.mkdir(parents=True, exist_ok=True)
    shutil.copytree(SRC, DST_SRC, dirs_exist_ok=True)

    # 带子目录的 module（objects / menus）：改为 <name>/mod.rs，使嵌套 mod 正确解析
    for name in ("objects", "menus"):
        single = DST_SRC / f"{name}.rs"
        subdir = DST_SRC / name
        if single.is_file() and subdir.is_dir():
            shutil.move(str(single), str(subdir / "mod.rs"))

    # framework.rs：替换 winit 依赖的 install + 按需字体候选换 OHOS 实现
    fw_path = DST_SRC / "framework.rs"
    fw_text = patch_framework_install(fw_path.read_text(encoding="utf-8"))
    fw_text = patch_framework_fonts(fw_text)
    fw_path.write_text(fw_text, encoding="utf-8", newline="\n")

    # contributors.rs 的 include_str! 相对路径：复制后位于 src/upstream/，需多一层 ..
    contrib = DST_SRC / "contributors.rs"
    contrib.write_text(
        contrib.read_text(encoding="utf-8").replace(
            'include_str!("../../../contributors/contributors.json")',
            'include_str!("../../../../../stencilcraft-upstream/contributors/contributors.json")',
        ),
        encoding="utf-8",
        newline="\n",
    )

    text = (SRC / "main.rs").read_text(encoding="utf-8")
    text = text.replace('#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]', "")
    text = strip_desktop_main(text)
    text = re.sub(r"#\[cfg\(target_arch = \"wasm32\"\)\]\s*fn main\(\)\s*\{[^}]*\}\s*", "", text)

    def add_path(match: re.Match[str]) -> str:
        indent, name = match.group(1), match.group(2)
        target = f"upstream/{name}/mod.rs" if (DST_SRC / name).is_dir() else f"upstream/{name}.rs"
        return f'{indent}#[path = "{target}"]\n{indent}mod {name};'

    text, n_mods = re.subn(r"(?m)^(\s*)mod ([A-Za-z_][A-Za-z0-9_]*);", add_path, text)
    # include! 在 crate 根展开时，文件头的内层文档注释（//!）不合法，改成普通注释。
    text = re.sub(r"(?m)^//!", "//", text)
    text = text.replace(
        'include_bytes!("../../../assets/app-icon/hicolor/256x256/apps/ai.storyteller.stencilcraft.png")',
        f'include_bytes!("{ICON_REL}")',
    )
    text = text.replace(
        'include_bytes!("../../../assets/app-icon/stencilcraft-nightly.png")',
        'include_bytes!("../../../../stencilcraft-upstream/assets/app-icon/stencilcraft-nightly.png")',
    )
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"synced {DST_SRC}; generated {OUT} ({len(text.splitlines())} lines, {n_mods} top-level mods)")


if __name__ == "__main__":
    main()
