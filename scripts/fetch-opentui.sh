#!/bin/sh
# Keep VERSION in sync with the opentui dependency in Cargo.toml.
set -eu

VERSION=0.9.17
PLATFORM=linux-x64
DEST=vendor/opentui-native
ARCHIVE="opentui-native-v${VERSION}-${PLATFORM}.zip"

TMP_DIR=$(mktemp -d)
trap 'rm -rf "$TMP_DIR"' EXIT

mkdir -p "$DEST"
curl -fsSL "https://github.com/anomalyco/opentui/releases/download/v${VERSION}/${ARCHIVE}" -o "${TMP_DIR}/${ARCHIVE}"
unzip -oq "${TMP_DIR}/${ARCHIVE}" -d "$DEST"
