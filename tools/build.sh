# Builds on a computer without the tools of Microsoft: `tools/build.sh [profile]`
# Needs llvm-mingw in the PATH (or its folder in LLVM_MINGW, or said in tools/local.sh) and the toolchain below.
cd "$(dirname "$0")/.."
[ -f tools/local.sh ] && . tools/local.sh
[ -n "$LLVM_MINGW" ] && export PATH="$LLVM_MINGW/bin:$PATH"
TOOLCHAIN=1.100.0-x86_64-pc-windows-gnullvm
# Stands in for the shader compiler of the Windows SDK.
FXC=target/tools/release/fxc.exe
[ -f $FXC ] || cargo +$TOOLCHAIN build --release --manifest-path tools/fxc/Cargo.toml --target-dir target/tools
export GPUI_FXC_PATH="$(cygpath -w "$PWD/$FXC")"
exec cargo +$TOOLCHAIN build --locked --bin lens --profile "${1:-release-fast}" --target x86_64-pc-windows-gnullvm
