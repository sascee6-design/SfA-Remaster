#!/bin/sh
set -e
LLVM_BIN="$(rustc +nightly --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin"
args=""
for arg in "$@"; do
    case "$arg" in
        -ldl) continue ;;
    esac
    args="$args \"$arg\""
done
eval exec "\"$LLVM_BIN/rust-lld\" -flavor gnu $args"
