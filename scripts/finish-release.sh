#!/usr/bin/env bash
# Finishes a version that GitHub built, on a computer that has the vendor's keys,
# and puts everything for a draft release into one folder. It publishes nothing.
#
#   BM_NOTICE_CHANNEL=<name> TAURI_SIGNING_PRIVATE_KEY_PASSWORD=<password> \
#     bash scripts/finish-release.sh <setup.exe> <update.exe> <signed.apk> <update key file> <empty folder>
#
# <setup.exe> and <update.exe> are the unsigned files of the workflow `desktop`;
# <signed.apk> comes from scripts/sign-phone-app.sh.
set -euo pipefail
setup=$1 update=$2 app=$3 key=$4 out=$5
here=$(dirname "$0")
version=$(node -p "require('./package.json').version")
name="$out/Business-Manager-$version"
mkdir -p "$out"
python3 "$here/fill-windows-installer.py" "$setup" "$name-setup.exe"
python3 "$here/fill-windows-installer.py" "$update" "$name-update.exe"
npx tauri signer sign --private-key-path "$key" --app-version "$version" "$name-update.exe" > /dev/null
node "$here/update-file.mjs" "$name-update.exe" "https://github.com/Lil-peaky72/business-manager/releases/download/v$version/Business-Manager-$version-update.exe" "$out/latest.json"
cp "$app" "$name.apk"
node "$here/release-notes.mjs" "$out/notes.md"
