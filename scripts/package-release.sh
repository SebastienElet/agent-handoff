#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
target=$(rustc -vV | sed -n 's/^host: //p')
case "$target" in
    aarch64-apple-darwin) variant=darwin-arm64 ;;
    x86_64-unknown-linux-gnu) variant=linux-x64-gnu ;;
    *) printf 'Unsupported release target: %s\n' "$target" >&2; exit 1 ;;
esac

metadata=$(cargo metadata --locked --no-deps --format-version 1)
version=$(jq -er '.packages[] | select(.name == "agent-handoff") | .version' <<< "$metadata")
target_directory=$(jq -er '.target_directory' <<< "$metadata")
revision=$(git rev-parse HEAD)
compiler=$(rustc --version)
archive="agent-handoff-$version-$variant.tar.gz"

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
payload="$staging/payload"
mkdir "$payload"
install -m 755 "$target_directory/release/agent-handoff" "$payload/agent-handoff"
cp -R skills "$payload/skills"
cp LICENSE THIRD_PARTY_LICENSES "$payload/"
jq -n --arg version "$version" --arg revision "$revision" --arg variant "$variant" \
    --arg target "$target" --arg rustc "$compiler" \
    '{version: $version, revision: $revision, variant: $variant, target: $target, rustc: $rustc}' \
    > "$payload/BUILD.json"
tar -czf "$staging/$archive" -C "$payload" agent-handoff skills LICENSE THIRD_PARTY_LICENSES BUILD.json
(cd "$staging" && shasum -a 256 "$archive" > "$archive.sha256")

mkdir -p dist
mv "$staging/$archive" "$staging/$archive.sha256" dist/
