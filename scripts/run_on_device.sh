#!/usr/bin/env bash
# StencilCraft 一键打包 + 安装（检查清单 §31.5 签名覆盖法、§49、§71 三件套）
# 前置：DevEco 已对本工程做过一次自动签名，真实 material 存于 signing/build-profile.local.json5
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DEVECO_SDK_HOME="${DEVECO_SDK_HOME:-C:/Program Files/Huawei/DevEco Studio/sdk}"
JBR="/c/Program Files/Huawei/DevEco Studio/jbr/bin"
NODE="/c/Program Files/Huawei/DevEco Studio/tools/node"
HVIGOR="/c/Program Files/Huawei/DevEco Studio/tools/hvigor/bin/hvigorw"
HDC="C:/Program Files/Huawei/DevEco Studio/sdk/default/openharmony/toolchains/hdc.exe"
LOCAL_CFG="signing/build-profile.local.json5"
HAP="entry/build/default/outputs/default/entry-default-signed.hap"

export DEVECO_SDK_HOME
export PATH="$JBR:$PATH"
export NODE_HOME="$NODE"

# 签名覆盖法：真实 material 只在打包期间覆盖根配置（§31.5 顺序铁律）
if [[ -f "$LOCAL_CFG" ]]; then
  cp -f "$LOCAL_CFG" build-profile.json5
  echo "[sign] 已用 $LOCAL_CFG 覆盖 build-profile.json5"
else
  echo "[sign] 未发现 $LOCAL_CFG，直接使用当前 build-profile.json5"
fi

echo "[hvigor] assembleHap ..."
bash "$HVIGOR" assembleHap --mode module -p product=default -p buildMode=release --no-daemon
[[ -f "$HAP" ]] || { echo "ERROR: 未生成 $HAP（检查 signingConfigs 是否为空）" >&2; exit 1; }
echo "[hvigor] 产物 $HAP $(stat -c %s "$HAP") B"

echo "[verify_hap] 静态校验 ..."
python scripts/verify_hap.py "$HAP"

echo "[hdc] 安装 ..."
cd "$(dirname "$HAP")"
MSYS_NO_PATHCONV=1 "$HDC" install -r -d "$(basename "$HAP")"

echo "[done] 安装完成，接下来执行：bash scripts/smoke_test.sh"
