#!/bin/sh
# Run after dist build --artifacts=all on Linux x86_64.
set -eu
cd "$(dirname "$0")/../target/distrib"
sha256sum -c sha256.sum
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
export HOME="$root" XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data"
export INSTALLER_NO_MODIFY_PATH=1 INSTALLER_DOWNLOAD_URL="file://$PWD"
export AE_CLI_UNMANAGED_INSTALL="$root/bin" AE_MCP_UNMANAGED_INSTALL="$root/bin"
sh ./ae-cli-installer.sh
sh ./ae-mcp-installer.sh
tar -xf ae-cli-x86_64-unknown-linux-musl.tar.xz -C "$root"
cd "$root"
corpus=ae-cli-x86_64-unknown-linux-musl/corpus
test -f "$corpus/maven.txt"
"$root/bin/ae" ask 'What is Maven?' --dir "$corpus" --json | grep -F '"status":"ok"'
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}' |
    "$root/bin/ae-mcp" --dir "$corpus" | grep -F '"protocolVersion"'
