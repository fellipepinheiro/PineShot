#!/bin/bash
# Compila o PineShot para Linux (x86_64) contra a glibc 2.28, para rodar em
# qualquer distribuição recente (Fedora 29+, Ubuntu 20.04+, Debian 10+...).
# Requer: rustup, zig e cargo-zigbuild (sem bibliotecas -dev da distro).
set -euo pipefail
REPO="$(cd "$(dirname "$0")/../.." && pwd)"
source ~/.cargo/env 2>/dev/null || true
export PATH="$HOME/.local/zig:$HOME/.local/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pineshot-target}"
# Scripts de build (executados no host) também precisam de um compilador C: usa o zig.
if ! command -v cc >/dev/null; then
  mkdir -p "$HOME/.local/bin"
  [ -x "$HOME/.local/bin/zcc" ] || { printf '#!/bin/sh\nexec zig cc "$@"\n' > "$HOME/.local/bin/zcc"; chmod +x "$HOME/.local/bin/zcc"; }
  ln -sf "$HOME/.local/bin/zcc" "$HOME/.local/bin/cc"
  export CC="$HOME/.local/bin/zcc"
  export HOST_CC="$CC"
fi
cd "$REPO"
cargo zigbuild --release --target x86_64-unknown-linux-gnu.2.28 "$@"
echo "BIN=$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/PineShot"
