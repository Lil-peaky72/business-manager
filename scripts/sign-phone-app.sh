#!/usr/bin/env bash
# Finishes a phone app that GitHub built: writes the vendor's notice channel into
# it, and signs it. So neither the channel nor the key has to be on GitHub.
#
#   BM_NOTICE_CHANNEL=<name> ANDROID_KEY_PASSWORD=<password> \
#     bash scripts/sign-phone-app.sh <built.apk> <key.p12> <signed.apk>
#
# Needs Python, Java, and the Android build tools (BUILD_TOOLS, or ANDROID_HOME).
set -euo pipefail
built=$1 key=$2 signed=$3
tools=${BUILD_TOOLS:-$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

python3 -I - "$built" "$work/filled.apk" <<'PY'
import os, sys, zipfile
slot = b"bm-" + b"0" * 61
name = os.environ["BM_NOTICE_CHANNEL"].strip().encode()
if not 20 <= len(name) <= len(slot) or not name.replace(b"-", b"").replace(b"_", b"").isalnum():
    sys.exit("The channel name needs 20 to 64 letters and numbers.")
with zipfile.ZipFile(sys.argv[1]) as old, zipfile.ZipFile(sys.argv[2], "w") as new:
    for item in old.infolist():
        data = old.read(item)
        if item.filename.endswith("/libbusiness_manager_lib.so"):
            if data.count(slot) != 1:
                sys.exit(f"{item.filename} has {data.count(slot)} places for the channel name, not one.")
            data = data.replace(slot, name.ljust(len(slot)))
            print(f"{item.filename}: the channel name is in")
        if not (item.filename.startswith("META-INF/") and item.filename.endswith((".SF", ".RSA", ".MF"))):
            new.writestr(item, data)
PY
"$tools/zipalign" -P 16 4 "$work/filled.apk" "$work/aligned.apk"
java -jar "$tools/lib/apksigner.jar" sign --v4-signing-enabled false --ks "$key" --ks-pass env:ANDROID_KEY_PASSWORD --out "$signed" "$work/aligned.apk"
java -jar "$tools/lib/apksigner.jar" verify "$signed"
echo "signed: $signed"
