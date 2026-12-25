#!/usr/bin/env bash
# Shared by Debian, Arch and Nix.
set -euo pipefail
here=$(dirname "$0")
share=$1 id=$2 executable=$3
name=$(sed -n 's/^picker-native-app = //p' "$here/../../../locales/en-US.ftl")
test -n "$name"
render() {
  sed -e "s|@ID@|$id|g" -e "s|@PATH@|/${id//.//}/search|g" -e "s|@NAME@|$name|g" \
      "$here/$1" |
    install -Dm644 /dev/stdin "$share/$2"
}
render gnome.ini.in "gnome-shell/search-providers/$id-search-provider.ini"
render krunner.desktop.in "krunner/dbusplugins/$id.desktop"
install -Dm644 /dev/stdin "$share/dbus-1/services/$id.service" <<SERVICE
[D-BUS Service]
Name=$id
Exec=$executable --gapplication-service
SERVICE
