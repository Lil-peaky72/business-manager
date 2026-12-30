#!/usr/bin/env bash
# Makes the Android project in src-tauri/gen, which is not kept in the repository.
set -euo pipefail
export NDK_HOME="${NDK_HOME:-$ANDROID_NDK_LATEST_HOME}"
npm run tauri -- android init --ci --skip-targets-install
npm run tauri -- icon src-tauri/icons/bm.svg
