#!/usr/bin/env python3
"""HAP 静态校验：bundleName / 版本 / 双 ABI ELF 架构 / 原版图标 md5 / 页面配置。

用法：python scripts/verify_hap.py entry/build/default/outputs/default/entry-default-signed.hap
"""
from __future__ import annotations

import hashlib
import json
import struct
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUNDLE = "cn.shaliuxin.stencilcraft"


def _app_meta() -> tuple[str, int]:
    """版本单一事实源：AppScope/app.json5（升级只改那里，校验不再硬编码）。"""
    import re

    text = (ROOT / "AppScope" / "app.json5").read_text(encoding="utf-8")
    name = re.search(r'"versionName"\s*:\s*"([^"]+)"', text)
    code = re.search(r'"versionCode"\s*:\s*(\d+)', text)
    assert name and code, "cannot parse versionName/versionCode from AppScope/app.json5"
    return name.group(1), int(code.group(1))


VERSION_NAME, VERSION_CODE = _app_meta()
LIB_NAME = "libstencilcraft.so"
ELF_MACHINE = {"arm64-v8a": 183, "x86_64": 62}
UPSTREAM_ICON = ROOT.parent / "stencilcraft-upstream/assets/app-icon/hicolor/256x256/apps/ai.storyteller.stencilcraft.png"


def main() -> int:
    hap = Path(sys.argv[1])
    expected_md5 = hashlib.md5(UPSTREAM_ICON.read_bytes()).hexdigest()
    for icon in [
        ROOT / "AppScope/resources/base/media/app_icon.png",
        ROOT / "entry/src/main/resources/base/media/app_icon.png",
    ]:
        actual = hashlib.md5(icon.read_bytes()).hexdigest()
        assert actual == expected_md5, f"icon mismatch: {icon} {actual} != {expected_md5}"

    with zipfile.ZipFile(hap) as z:
        names = z.namelist()
        app_json = json.loads(z.read("AppScope/app.json5")) if "AppScope/app.json5" in names else None
        module_json = json.loads(z.read("module.json")) if "module.json" in names else None
        # HarmonyOS HAP 常把 app.json5 编译进 resources 或 module.json；逐项核对可发现的字段
        blob = b"\n".join(z.read(n) for n in names if n in ("module.json", "AppScope/app.json5", "resources/base/profile/main_pages.json"))
        assert BUNDLE.encode() in blob, f"bundleName {BUNDLE} not in HAP metadata"
        assert VERSION_NAME.encode() in blob, f"versionName {VERSION_NAME} not in HAP metadata"
        for abi, machine in ELF_MACHINE.items():
            entry = f"libs/{abi}/{LIB_NAME}"
            assert entry in names, f"missing {entry}"
            data = z.read(entry)
            assert data[:5] == b"\x7fELF\x02" and struct.unpack_from("<H", data, 18)[0] == machine, f"bad ELF: {entry}"
        packaged = {n.split("/")[1] for n in names if n.startswith("libs/") and n.count("/") >= 2}
        assert packaged == set(ELF_MACHINE), f"unexpected ABIs: {packaged}"
        icon_entries = [n for n in names if n.endswith("app_icon.png")]
        assert icon_entries, "no app_icon.png inside HAP"
        for n in icon_entries:
            md5 = hashlib.md5(z.read(n)).hexdigest()
            assert md5 == expected_md5, f"HAP icon mismatch {n}: {md5} != {expected_md5}"
        assert not [n for n in names if n.lower().endswith((".wasm", ".html", ".js"))], "web assets remain"
        pages = json.loads(z.read("resources/base/profile/main_pages.json"))
        assert pages.get("src") == ["pages/Index"], f"unexpected pages: {pages}"
        print(f"HAP verified: {hap}")
        print(f"  bundle={BUNDLE} version={VERSION_NAME} ({VERSION_CODE})")
        print(f"  ABIs={sorted(packaged)}  icon_md5={expected_md5}  icon_entries={icon_entries}")
        print(f"  size={hap.stat().st_size} bytes  signed={'signed' in hap.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
