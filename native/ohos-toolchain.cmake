# CMake toolchain for HarmonyOS cross-builds on Windows (NDK PE clang.exe).
# Used by aws-lc-sys via CMAKE_TOOLCHAIN_FILE. The compiler/target/sysroot are supplied
# by build_native.sh per ABI through environment variables, avoiding Strawberry gcc
# being auto-detected by CMake on Windows.
set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR "$ENV{OHOS_CMAKE_ARCH}")
set(CMAKE_C_COMPILER "$ENV{OHOS_CLANG}")
set(CMAKE_CXX_COMPILER "$ENV{OHOS_CLANG}")
set(CMAKE_ASM_COMPILER "$ENV{OHOS_CLANG}")
set(CMAKE_AR "$ENV{OHOS_AR}")
set(CMAKE_RANLIB "$ENV{OHOS_RANLIB}")
set(CMAKE_SYSROOT "$ENV{OHOS_SYSROOT}")
set(CMAKE_C_FLAGS_INIT "$ENV{OHOS_TARGET_FLAGS}")
set(CMAKE_CXX_FLAGS_INIT "$ENV{OHOS_TARGET_FLAGS}")
set(CMAKE_ASM_FLAGS_INIT "$ENV{OHOS_TARGET_FLAGS}")
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
