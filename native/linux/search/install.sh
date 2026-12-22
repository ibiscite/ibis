#!/usr/bin/env bash
# Shared by Debian, Arch, Nix and the /app staging tree.
set -euo pipefail
here=$(dirname "$0")
share=$1 id=$2 executable=$3
disabled=false enabled=true
if [[ ${4:-} == flatpak ]]; then
  disabled=true enabled=false
fi
name=$(sed -n 's/^picker-native-app = //p' "$here/../../../locales/en-US.ftl")
test -n "$name"
render() {
  sed -e "s|@ID@|$id|g" -e "s|@PATH@|/${id//.//}/search|g" -e "s|@NAME@|$name|g" \
      -e "s|@DISABLED@|$disabled|g" -e "s|@ENABLED@|$enabled|g" "$here/$1" |
    install -Dm644 /dev/stdin "$share/$2"
}
render gnome.ini.in "gnome-shell/search-providers/$id-search-provider.ini"
render krunner.desktop.in "krunner/dbusplugins/$id.desktop"
install -Dm644 /dev/stdin "$share/dbus-1/services/$id.service" <<SERVICE
[D-BUS Service]
Name=$id
Exec=$executable --gapplication-service
SERVICE
