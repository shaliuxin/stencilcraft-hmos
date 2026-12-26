#!/usr/bin/env bash
# 为 stencilcraft-hmos 生成一份【本地】调试签名（OpenHarmony 本地 CA 链），
# 绑定专属 bundle 名 cn.shaliuxin.stencilcraft（包名铁律：绝不照抄旧项目的 .p7b）。
# 产出 signing/ 下的 .cer/.p12/.p7b，供 build-profile.json5 引用。
#
# 注意：这是本地自签 CA 链，产出的 profile issuer="pki_internal"。
# hvigor SignHap 接受它；若真机不信任本地 profile，请在 DevEco Studio
# 「File → Project Structure → Signing Configs → 自动签名」为 cn.shaliuxin.stencilcraft
# 重新签发 AGC 调试 profile，并回写 build-profile.json5 的 material 四件套。
#
# 用法（口令与设备 UDID 不入库，从环境变量读取）：
#   export SC_KEYPW=<本地调试 CA 密钥口令>
#   export SC_STOREPW=<本地调试 CA 库口令>
#   export SC_UID1=<设备UDID>   # hdc shell "bm get --udid"
#   bash scripts/make_stencilcraft_signing.sh
set -euo pipefail

DEVECO="${DEVECO_HOME:-/c/Program Files/Huawei/DevEco Studio}"
JAVA="$DEVECO/jbr/bin/java.exe"
SIGTOOL="$DEVECO/sdk/default/openharmony/toolchains/lib/hap-sign-tool.jar"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/signing"
BUNDLE="${SC_BUNDLE:-cn.shaliuxin.stencilcraft}"
KEYALIAS="stencilcraft-debug"
KEYPW="${SC_KEYPW:?请 export SC_KEYPW（本地调试 CA 密钥口令，勿入库）}"
STOREPW="${SC_STOREPW:?请 export SC_STOREPW（本地调试 CA 库口令，勿入库）}"
UID1="${SC_UID1:?请 export SC_UID1（设备 UDID，勿入库）}"
UID2="${SC_UID2:-$UID1}"

mkdir -p "$OUT"
cd "$OUT"
echo "bundle=$BUNDLE out=$OUT"
rm -f root.jks root-ca.cer app-sub.jks app-sub-ca.cer app.p12 app-cert.cer profile.jks profile-ca.cer profile-cert.cer app-profile.json app-leaf.pem app-leaf.der stencilcraft-debug.p7b
run() { echo "+ $JAVA -jar $SIGTOOL $*"; "$JAVA" -jar "$SIGTOOL" "$@" 2>&1 | grep -iE "success|error|exception" | tail -2 || true; }

run generate-keypair -keyAlias oh-root-ca -keyAlg ECC -keySize NIST-P-256 \
  -keystoreFile root.jks -keystorePwd "$STOREPW" -keyPwd "$KEYPW"

run generate-ca -keyAlias oh-root-ca -keyAlg ECC -keySize NIST-P-256 -signAlg SHA256withECDSA \
  -subject "C=CN,O=stencilcraft,OU=dev,CN=StencilCraft Root CA" \
  -keystoreFile root.jks -keystorePwd "$STOREPW" -keyPwd "$KEYPW" \
  -outFile root-ca.cer

run generate-keypair -keyAlias oh-app-sub-ca -keyAlg ECC -keySize NIST-P-256 \
  -keystoreFile app-sub.jks -keystorePwd "$STOREPW" -keyPwd "$KEYPW"
run generate-ca -keyAlias oh-app-sub-ca -keyAlg ECC -keySize NIST-P-256 -signAlg SHA256withECDSA \
  -issuer "C=CN,O=stencilcraft,OU=dev,CN=StencilCraft Root CA" \
  -issuerKeyAlias oh-root-ca -issuerKeyPwd "$KEYPW" -issuerKeystorePwd "$STOREPW" -issuerKeystoreFile root.jks \
  -subject "C=CN,O=stencilcraft,OU=dev,CN=StencilCraft App Signing CA" \
  -keystoreFile app-sub.jks -keystorePwd "$STOREPW" -keyPwd "$KEYPW" \
  -outFile app-sub-ca.cer

run generate-keypair -keyAlias "$KEYALIAS" -keyAlg ECC -keySize NIST-P-256 \
  -keystoreFile app.p12 -keystorePwd "$STOREPW" -keyPwd "$KEYPW"

run generate-app-cert -keyAlias "$KEYALIAS" -keyPwd "$KEYPW" \
  -issuer "C=CN,O=stencilcraft,OU=dev,CN=StencilCraft App Signing CA" \
  -issuerKeyAlias oh-app-sub-ca -issuerKeyPwd "$KEYPW" -issuerKeystorePwd "$STOREPW" -issuerKeystoreFile app-sub.jks \
  -subject "C=CN,O=stencilcraft,OU=dev,CN=stencilcraft-hmos" \
  -validity 3650 -signAlg SHA256withECDSA \
  -keystoreFile app.p12 -keystorePwd "$STOREPW" \
  -outForm certChain -rootCaCertFile root-ca.cer -subCaCertFile app-sub-ca.cer \
  -outFile app-cert.cer

run generate-keypair -keyAlias oh-profile-ca -keyAlg ECC -keySize NIST-P-256 \
  -keystoreFile profile.jks -keystorePwd "$STOREPW" -keyPwd "$KEYPW"

run generate-ca -keyAlias oh-profile-ca -keyAlg ECC -keySize NIST-P-256 -signAlg SHA256withECDSA \
  -issuer "C=CN,O=stencilcraft,OU=dev,CN=StencilCraft Root CA" \
  -issuerKeyAlias oh-root-ca -issuerKeyPwd "$KEYPW" -issuerKeystorePwd "$STOREPW" -issuerKeystoreFile root.jks \
  -subject "C=CN,O=stencilcraft,OU=dev,CN=StencilCraft Profile CA" \
  -keystoreFile profile.jks -keystorePwd "$STOREPW" -keyPwd "$KEYPW" \
  -outFile profile-ca.cer

run generate-profile-cert -keyAlias oh-profile-ca -keyPwd "$KEYPW" \
  -issuer "C=CN,O=stencilcraft,OU=dev,CN=StencilCraft Profile CA" \
  -issuerKeyAlias oh-profile-ca -issuerKeyPwd "$KEYPW" -issuerKeystorePwd "$STOREPW" -issuerKeystoreFile profile.jks \
  -subject "C=CN,O=stencilcraft,OU=dev,CN=StencilCraft Provision Profile Debug" \
  -validity 3650 -signAlg SHA256withECDSA \
  -rootCaCertFile root-ca.cer -subCaCertFile profile-ca.cer \
  -outForm certChain -keystoreFile profile.jks -keystorePwd "$STOREPW" -outFile profile-cert.cer

NB=$(date -u +%s); NA=$((NB + 3*365*24*3600))
awk '/-----BEGIN CERTIFICATE-----/{f=1} f{print} /-----END CERTIFICATE-----/{exit}' app-cert.cer > app-leaf.pem
openssl x509 -in app-leaf.pem -outform DER -out app-leaf.der
APP_B64=$(python -c "import base64;print(base64.urlsafe_b64encode(open('app-leaf.der','rb').read()).decode())")
cat > app-profile.json <<EOF
{
  "version-name": "0.1.0",
  "version-code": 100,
  "uuid": "3f8a1c74-92b6-4e51-8d03-stencilcraft1",
  "validity": { "not-before": $NB, "not-after": $NA },
  "type": "debug",
  "bundle-info": {
    "developer-id": "55530755",
    "development-certificate": "$APP_B64",
    "bundle-name": "$BUNDLE",
    "apl": "normal",
    "app-feature": "hos_normal_app",
    "app-identifier": "6917620714977119981"
  },
  "baseapp-info": {},
  "permissions": {},
  "debug-info": { "device-ids": ["$UID1", "$UID2"], "device-id-type": "udid" },
  "acls": { "allowed-acls": [] },
  "app-privilege-capabilities": [],
  "issuer": "pki_internal"
}
EOF

run sign-profile -mode localSign -keyAlias oh-profile-ca -keyPwd "$KEYPW" \
  -profileCertFile profile-cert.cer -inFile app-profile.json \
  -signAlg SHA256withECDSA -keystoreFile profile.jks -keystorePwd "$STOREPW" \
  -outFile stencilcraft-debug.p7b

echo "=== 产物 ==="
ls -la "$OUT"/*.cer "$OUT"/*.p12 "$OUT"/*.p7b
echo "=== 校验 p7b ==="
"$JAVA" -jar "$SIGTOOL" verify-profile -inFile "$OUT/stencilcraft-debug.p7b" 2>&1 | grep -iE "verifiedPassed|message|bundle-name" | head
