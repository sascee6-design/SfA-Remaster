#!/bin/sh
set -eu
SYSROOT="$(rustc --print sysroot)"
export AR="$SYSROOT/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-ar"
export RUSTFLAGS="-C link-arg=--emit-relocs -C target-cpu=generic -C force-frame-pointers=no -C force-unwind-tables=no -C llvm-args=-fp-contract=fast -C llvm-args=-enable-dfa-jump-thread -Z location-detail=none -Z mir-opt-level=4 -C link-arg=--gc-sections -C link-arg=--icf=all -C link-arg=-O3 -C link-arg=--as-needed"
cargo build --release --config 'profile.release.strip="none"'
BIN="target/x86_64-unknown-linux-gnu/release/blackscreen"
llvm-bolt "$BIN" -instrument -o "${BIN}.inst"
"${BIN}.inst"
llvm-bolt "$BIN" \
  -data=/tmp/prof.fdata \
  -o "${BIN}.bolt" \
  -reorder-blocks=ext-tsp \
  -reorder-functions=hfsort \
  -split-functions \
  -split-all-cold \
  -split-eh \
  -icf=1 \
  -dyno-stats
"$SYSROOT/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-strip" --strip-all "${BIN}.bolt"
