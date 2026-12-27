#!/usr/bin/env bash
set -euo pipefail

TARGET=aarch64-linux-android
OUT=android.hardware.vibrator-service.evergreen

echo ">> cargo build --release --target ${TARGET}"
cargo build --release --target "${TARGET}"

SRC="target/${TARGET}/release/vibrator-service"
cp -f "${SRC}" "./${OUT}"
chmod 0755 "./${OUT}"

echo ">> DONE: ./${OUT}"
ls -lh "./${OUT}" | awk '{print ">> Size: "$5}'
