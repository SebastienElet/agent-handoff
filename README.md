# Agent Handoff

`agent-handoff` reads a Stop event and its transcript, then requests the companion `handoff`
skill when context usage reaches the threshold. The agent runs the skill and writes a resume
prompt for the next session.

## Install

Choose a tagged release and the archive for your platform. GitHub Actions builds and checks
`darwin-arm64` on macOS 26 and `linux-x64-gnu` on Ubuntu 24.04.
[GitHub Releases](https://github.com/SebastienElet/agent-handoff/releases)

| Platform | Archive suffix |
| --- | --- |
| macOS ARM64 | `darwin-arm64` |
| Linux x64 with glibc | `linux-x64-gnu` |

Set `tag` to the version you chose and change `variant` for Linux. The commands verify the
download against its SHA-256 sidecar before extracting it into a versioned directory.

```sh
(
  set -eu
  tag=vX.Y.Z
  variant=darwin-arm64
  archive="agent-handoff-${tag#v}-$variant.tar.gz"
  base="https://github.com/SebastienElet/agent-handoff/releases/download/$tag"
  install_root="${XDG_DATA_HOME:-$HOME/.local/share}/agent-handoff"
  install_dir="$install_root/$tag"

  mkdir -p "$install_root"
  test ! -e "$install_dir" && test ! -L "$install_dir" || exit 1
  downloads=$(mktemp -d "$install_root/.install.XXXXXX")
  trap 'rm -rf "$downloads"' EXIT
  cd "$downloads"
  curl -fsSLO "$base/$archive"
  curl -fsSLO "$base/$archive.sha256"
  shasum -a 256 -c "$archive.sha256"

  mkdir payload
  tar -xzf "$archive" -C payload
  mv payload "$install_dir"
)
```

The archive contains the native executable, `skills/handoff`, both license files and
`BUILD.json` with the package version, Git revision, target and compiler.

## Activate the hook and skill

Add this handler to `hooks.Stop` and keep any existing handlers. Use the absolute path to
the extracted `agent-handoff` executable. If the path contains spaces, quote it inside
the command string.

```json
{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          { "type": "command", "command": "/absolute/path/to/agent-handoff" }
        ]
      }
    ]
  }
}
```

- **Claude Code.** Use `~/.claude/settings.json` and link the extracted `skills/handoff`
  directory as `~/.claude/skills/handoff`. The hook uses `HANDOFF_TOKEN_THRESHOLD` or
  `CLAUDE_CODE_AUTO_COMPACT_WINDOW` from its environment. Verify the registration with
  `/hooks` and invoke the skill with `/handoff`. [Hooks reference](https://code.claude.com/docs/en/hooks)
- **Codex.** Use `${CODEX_HOME:-$HOME/.codex}/hooks.json` for standalone user hook settings
  and link the extracted skill directory as `~/.agents/skills/handoff`. Review and trust
  the new command with `/hooks` and invoke the skill with `$handoff`.
  [Hooks](https://developers.openai.com/codex/hooks) · [Skills](https://developers.openai.com/codex/skills)

Inspect the skill destination before linking so you can preserve any existing installation.
The hook requests the skill when the threshold is reached. You can also invoke it directly.

## Hook contract

The binary reads one JSON object from stdin with `hook_event_name: "Stop"` (Claude Code) or
`event: "Stop"` (Codex), a nonempty `session_id` and `transcript_path`, and an optional boolean
`stop_hook_active`. Session IDs use ASCII letters, digits, `.`, `_` and `-`, excluding `.`
and `..`. Both event names, when present, must be `Stop`. The binary ignores CLI arguments.

Claude transcripts use non-sidechain assistant usage records. Codex transcripts use the latest
retained `token_count` usage and context window. Invalid retained JSON is an error. A transcript
without usable usage produces a silent success.

A nonempty `HANDOFF_TOKEN_THRESHOLD` sets an absolute token threshold. Otherwise the threshold
is 85% of the context window, rounded down, using the Codex transcript window or
`CLAUDE_CODE_AUTO_COMPACT_WINDOW` for Claude Code. Explicit values must be positive decimal safe
integers. Usage at or above the threshold triggers the request.

Success exits 0, either silently or with a JSON `decision: "block"` and a `reason` requesting
`/handoff` or `$handoff`. Input, transcript and configuration errors exit 1. Filesystem and
output failures exit 3. Diagnostics go to stderr.

## State and rollback

State lives at `$XDG_STATE_HOME/dotfiles/handoff/<session_id>`. If XDG state is absent or empty,
the fallback is `$HOME/.local/state/dotfiles/handoff/<session_id>`. Regular-file sentinels in
this historical namespace suppress replay before transcript access. Recursive Stop events
return silently. Exclusive sentinel creation lets one concurrent invocation emit the request.
The sentinel is created before writing to stdout and stays present if writing fails.

Keep the previous binary and skill directory, and record their hook and skill paths before
switching versions. To roll back, restore the previous Stop command and skill link while
preserving other handlers and the state directory. If you need to reinstall a previous release
with native assets, repeat the install steps with its exact tag and verify its own checksum.

## Develop and release

Run the checks with the toolchain pinned in `rust-toolchain.toml`.

```sh
cargo fmt --all --check
cargo check --workspace --all-targets --all-features --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --all-features --no-deps --locked
cargo build --release --locked
```

On either supported target, reproduce the packaging and isolated execution check with Bash,
`file`, `jq`, `tar` and `shasum`. Use the version in `Cargo.toml` and the variant for your platform.

```sh
bash scripts/package-release.sh
bash scripts/verify-release.sh dist/agent-handoff-X.Y.Z-darwin-arm64.tar.gz
```

To publish, update the version in `Cargo.toml` and regenerate `Cargo.lock`. After the version
change lands on `main` and CI passes, create and push a matching `vX.Y.Z` tag on that commit.
Start the publish workflow manually for that tag:

```sh
gh workflow run publish.yml --repo SebastienElet/agent-handoff --ref vX.Y.Z
```

The workflow builds and verifies the native archives on both targets, then attaches each archive
and its checksum to a GitHub Release for that tag. Pushing a tag does not publish a release.

If publication is interrupted, inspect the release and its assets before rerunning the workflow.
If a draft remains, remove the incomplete draft before retrying and keep the tag.
[GitHub CLI release creation](https://cli.github.com/manual/gh_release_create)
