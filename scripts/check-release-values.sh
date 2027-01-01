#!/usr/bin/env bash
# Says in a minute whether the five values that the developer pasted on GitHub
# are whole and fit together. Shows none of them. For the workflow `release`.
set -uo pipefail
bad=0
wrong() { echo "::error::$1 Paste it again under Settings, Secrets and variables, Actions."; bad=1; }
clean() { tr -d '[:space:]' <<< "${!1:-}"; }
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT

[[ $(clean CHANNEL) =~ ^[A-Za-z0-9_-]{16,64}$ ]] || wrong "BM_NOTICE_CHANNEL is missing or not whole."

# The apps of the customers must know the key, or they would refuse the update.
echo probe > "$folder/probe"
export TAURI_SIGNING_PRIVATE_KEY=$(clean TAURI_SIGNING_PRIVATE_KEY) TAURI_SIGNING_PRIVATE_KEY_PASSWORD=$(tr -d '\r\n' <<< "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}")
if npx tauri signer sign "$folder/probe" > /dev/null 2>&1; then
  node -e '
    const { readFileSync } = require("fs"), line = (text) => Buffer.from(Buffer.from(text.trim(), "base64").toString().split("\n")[1], "base64").subarray(2, 10).toString("hex");
    const known = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).plugins.updater.pubkey;
    process.exit(line(readFileSync(process.argv[1], "utf8")) === line(known) ? 0 : 1);' "$folder/probe.sig" \
    || wrong "TAURI_SIGNING_PRIVATE_KEY is not the key that the apps of your customers know."
else
  wrong "TAURI_SIGNING_PRIVATE_KEY or its password TAURI_SIGNING_PRIVATE_KEY_PASSWORD is not right."
fi

if clean ANDROID_KEY | base64 -d > "$folder/phone.p12" 2> /dev/null && [ -s "$folder/phone.p12" ]; then
  export PHONE=$(tr -d '\r\n' <<< "${ANDROID_KEY_PASSWORD:-}")
  keytool -list -keystore "$folder/phone.p12" -storetype PKCS12 -storepass:env PHONE > /dev/null 2>&1 \
    || wrong "ANDROID_KEY or its password ANDROID_KEY_PASSWORD is not right."
else
  wrong "ANDROID_KEY is missing or not whole."
fi
[ "$bad" = 0 ] && echo "All five values are whole and fit together."
exit "$bad"
