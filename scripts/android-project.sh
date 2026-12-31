#!/usr/bin/env bash
# Makes the Android project in src-tauri/gen, which is not kept in the repository.
set -euo pipefail
export NDK_HOME="${NDK_HOME:-$ANDROID_NDK_LATEST_HOME}"
npm run tauri -- android init --ci --skip-targets-install
npm run tauri -- icon src-tauri/icons/bm.svg
# A changed text size, SIM card or keyboard must not close the open page: someone may be typing a sale.
python3 - src-tauri/gen/android/app/src/main/AndroidManifest.xml <<'PY'
import re, sys
path = sys.argv[1]
text = open(path, encoding="utf-8").read()
more = "mcc|mnc|touchscreen|navigation|density|layoutDirection|colorMode|fontScale|fontWeightAdjustment"
text, changed = re.subn(r'android:configChanges="([^"]*)"', rf'android:configChanges="\1|{more}"', text)
assert changed == 1, "the project's manifest looks different now"
open(path, "w", encoding="utf-8").write(text)
PY
