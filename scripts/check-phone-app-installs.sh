#!/usr/bin/env bash
# Installs the published phone app as a customer does: over the version before,
# and on a phone that never had it. Needs a running phone (start-phone.sh).
#
#   bash scripts/check-phone-app-installs.sh <before.apk> <now.apk>
set -uo pipefail
before=$1 now=$2 app=com.businessmanager.mobile
wrong=0
version() { adb shell dumpsys package $app | tr -d '\r' | sed -n 's/.*versionName=//p' | head -1; }
# What Android answers, in one line.
put() { adb install -r "$1" 2>&1 | grep -vE '^(Performing|Serving|All files)' | tr '\n' ' '; }
expect() { if [ "$2" = "$3" ]; then echo "ok: $1"; else echo "WRONG: $1: $2, and not $3"; wrong=1; fi; }

echo "Android $(adb shell getprop ro.build.version.release | tr -d '\r'), $(adb shell getprop ro.product.cpu.abilist | tr -d '\r')"
new=$(unzip -p "$now" AndroidManifest.xml | wc -c)
[ "$new" -gt 0 ] || { echo "the file is not an app"; exit 1; }

expect "the version before installs" "$(put "$before")" "Success "
old=$(version)
expect "the new version installs over it" "$(put "$now")" "Success "
current=$(version)
echo "updated: $old -> $current"
[ "$old" != "$current" ] || { echo "WRONG: the version is still $old"; wrong=1; }

adb shell am start -W -n $app/.MainActivity > /dev/null
sleep 25
if [ -n "$(adb shell pidof $app | tr -d '\r')" ]; then echo "ok: it opens and stays open"; else echo "WRONG: it closed by itself"; adb logcat -b crash -d | tail -40; wrong=1; fi
adb exec-out screencap -p > installed.png

# What people see when something else is the matter.
echo "the older version over the newer: $(put "$before")"
adb uninstall $app > /dev/null
expect "the new version installs on a phone without it" "$(put "$now")" "Success "
adb uninstall $app > /dev/null
head -c $(( $(stat -c %s "$now") * 6 / 10 )) "$now" > part.apk
echo "a file that was not downloaded completely: $(put part.apk)"
exit $wrong
