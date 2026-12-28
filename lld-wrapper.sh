#!/bin/sh
SYSROOT="$(rustc --print sysroot)"
LLD="$SYSROOT/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
SHARED=0
set -- "$@"
ARGS=""
NL='
'
for arg in "$@"; do
  case "$arg" in
    -m64|-B*|-fuse-ld=*|-nodefaultlibs|-Wl,--eh-frame-hdr)
      [ "$arg" = "-Wl,--eh-frame-hdr" ] && ARGS="${ARGS}${NL}--eh-frame-hdr"
      ;;
    -shared)
      SHARED=1
      ARGS="${ARGS}${NL}-shared"
      ;;
    -Wl,*)
      IFS=,
      for sub in ${arg#-Wl,}; do
        if [ "${BOLT_PREP:-0}" = "1" ] && [ "$sub" = "--strip-all" ]; then
          continue
        fi
        ARGS="${ARGS}${NL}${sub}"
      done
      unset IFS
      ;;
    -flavor|gnu)
      ;;
    --strip-all)
      if [ "${BOLT_PREP:-0}" = "1" ]; then
        continue
      fi
      ARGS="${ARGS}${NL}${arg}"
      ;;
    *)
      ARGS="${ARGS}${NL}${arg}"
      ;;
  esac
done
IFS="$NL"
set -- $ARGS
unset IFS
if [ "$SHARED" -eq 1 ]; then
  exec "$LLD" -flavor gnu \
    -L/usr/lib/x86_64-linux-gnu \
    -L/usr/lib/gcc/x86_64-linux-gnu/12 \
    /usr/lib/x86_64-linux-gnu/crti.o \
    /usr/lib/gcc/x86_64-linux-gnu/12/crtbeginS.o \
    "$@" \
    /usr/lib/gcc/x86_64-linux-gnu/12/crtendS.o \
    /usr/lib/x86_64-linux-gnu/crtn.o
else
  EXTRA=""
  if [ "${BOLT_PREP:-0}" = "1" ]; then
    EXTRA="--emit-relocs"
  fi
  exec "$LLD" -flavor gnu \
    -dynamic-linker /lib64/ld-linux-x86-64.so.2 \
    -L/usr/lib/x86_64-linux-gnu \
    -L/usr/lib/gcc/x86_64-linux-gnu/12 \
    /usr/lib/x86_64-linux-gnu/Scrt1.o \
    /usr/lib/x86_64-linux-gnu/crti.o \
    /usr/lib/gcc/x86_64-linux-gnu/12/crtbeginS.o \
    $EXTRA \
    "$@" \
    /usr/lib/gcc/x86_64-linux-gnu/12/crtendS.o \
    /usr/lib/x86_64-linux-gnu/crtn.o
fi
