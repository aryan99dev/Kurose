#!/usr/bin/env bash
# Configure a 64-bit C toolchain for bundled SQLite on machines whose only system
# compiler is 32-bit MinGW. Expects a portable MinGW at .tools/mingw64 (gitignored).
#
#   source scripts/dev-env.sh
#   cargo test --workspace
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MINGW="$ROOT/.tools/mingw64"

if [ -x "$MINGW/bin/gcc.exe" ]; then
    export PATH="$MINGW/bin:$PATH"
    export CC="$MINGW/bin/gcc.exe"
    export CXX="$MINGW/bin/g++.exe"
    export AR="$MINGW/bin/ar.exe"
    echo "kurose: using $MINGW"
else
    echo "kurose: no .tools/mingw64 found; using the system compiler"
fi
