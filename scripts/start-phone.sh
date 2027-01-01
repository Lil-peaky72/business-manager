#!/usr/bin/env bash
# Starts an emulated Android phone on a GitHub runner, and waits for it.
set -euo pipefail
phone="system-images;android-${ANDROID_API:-34};google_apis;x86_64"
echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' | sudo tee /etc/udev/rules.d/99-kvm.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --name-match=kvm
export ANDROID_AVD_HOME="$HOME/.android/avd"
mkdir -p "$ANDROID_AVD_HOME"
tools="$ANDROID_HOME/cmdline-tools/latest/bin"
(yes || true) | "$tools/sdkmanager" --install emulator platform-tools "$phone" > /dev/null
echo no | "$tools/avdmanager" create avd --name phone --package "$phone" --device pixel_5
"$ANDROID_HOME/emulator/emulator" -help-gpu || true
echo "$ANDROID_HOME/platform-tools" >> "$GITHUB_PATH"
nohup "$ANDROID_HOME/emulator/emulator" -avd phone -no-window -no-audio -no-boot-anim -no-snapshot -gpu "${PHONE_GPU:-swangle_indirect}" -memory 3072 > emulator.log 2>&1 &
export PATH="$PATH:$ANDROID_HOME/platform-tools"
timeout 300 adb wait-for-device shell 'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 2; done'
adb shell settings put global window_animation_scale 0
adb shell settings put global transition_animation_scale 0
