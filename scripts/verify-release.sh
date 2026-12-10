#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 ]]; then
    printf 'Usage: %s path/to/agent-handoff-<version>-<variant>.tar.gz\n' "$0" >&2
    exit 1
fi

archive_directory=$(cd "$(dirname "$1")" && pwd)
archive=$(basename "$1")
(cd "$archive_directory" && shasum -a 256 "$archive" | cmp - "$archive.sha256")

installation=$(mktemp -d)
trap 'rm -rf "$installation"' EXIT
cd "$installation"
tar -xzf "$archive_directory/$archive"
test -x ./agent-handoff
for file in skills/handoff/SKILL.md LICENSE THIRD_PARTY_LICENSES; do
    test -s "$file"
done

target=$(jq -er --arg archive "$archive" '
    select("agent-handoff-\(.version)-\(.variant).tar.gz" == $archive
        and (.revision | test("^[0-9a-f]{40}$"))
        and (.rustc | startswith("rustc ")))
    | .target
' BUILD.json)
binary_format=$(LC_ALL=C file -b ./agent-handoff)
case "$target:$archive:$binary_format" in
    aarch64-apple-darwin:*-darwin-arm64.tar.gz:Mach-O*" executable arm64"*) ;;
    x86_64-unknown-linux-gnu:*-linux-x64-gnu.tar.gz:ELF*" x86-64,"*"/ld-linux-x86-64.so.2"*) ;;
    *) printf 'Unexpected binary format for %s (%s): %s\n' "$archive" "$target" "$binary_format" >&2; exit 1 ;;
esac

printf '%s\n' '{"type":"assistant","isSidechain":false,"message":{"usage":{"input_tokens":85000}}}' > transcript.jsonl
jq -n --arg transcript_path "$PWD/transcript.jsonl" \
    '{hook_event_name: "Stop", session_id: "release-smoke", transcript_path: $transcript_path}' > event.json
env -i PATH= XDG_STATE_HOME="$PWD/state" CLAUDE_CODE_AUTO_COMPACT_WINDOW=100000 \
    ./agent-handoff < event.json > result.json 2> stderr
test ! -s stderr
jq -e '.decision == "block" and (.reason | contains("Use /handoff"))' result.json > /dev/null
test -f state/dotfiles/handoff/release-smoke
printf 'Verified %s outside the checkout\n' "$archive"
