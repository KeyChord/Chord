#!/bin/sh
# Sets up a development build of Chord from a fresh clone, on macOS:
#
#   git clone https://github.com/KeyChord/Chord && ./Chord/setup-dev.sh
#
# This part installs what the rest needs: the Command Line Tools, rustup and proto, the Bun and
# Rust versions this repository pins (.prototools), and its dependencies. Then it hands over to
# `_setup-dev` (packages/dev/improve/chord/configs/dev/setup), which fetches the Bun runtime,
# builds, signs, installs and opens `Chord (Development)`. Arguments are passed on to it; see
# `./setup-dev.sh --help`. Every step checks first, so running it again is always safe.
#
# With --json, each step prints one JSON line on stdout and everything else goes to stderr.
set -eu
cd "$(dirname "$0")"

json=false
check=false
for arg in "$@"; do
  case $arg in
    --json) json=true ;;
    --check) check=true ;;
    --help | -h)
      # The options belong to _setup-dev, which needs the dependencies installed.
      [ -d node_modules ] && exec bun packages/dev/improve/chord/configs/dev/setup/_setup-dev.ts --help
      sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
  esac
done

# step id, title, status[, detail]: the same events `_setup-dev --json` prints.
report() {
  if $json; then
    printf '{"step":"%s","title":"%s","status":"%s","detail":"%s"}\n' "$1" "$2" "$3" "${4:-}"
  elif [ "$3" = running ]; then
    printf '\n→ %s\n' "$2"
  else
    case $3 in ok | done) mark='✓' ;; missing) mark='·' ;; action-required) mark='!' ;; *) mark='✗' ;; esac
    printf '%s %s%s\n' "$mark" "$2" "${4:+: $4}"
  fi
}

# Subprocess output: stderr in JSON mode, so stdout stays one event per line.
quietly() {
  if $json; then "$@" >&2; else "$@"; fi
}

if [ "$(uname -s)" != Darwin ]; then
  report platform Platform failed "setup-dev.sh is for macOS; see development.md for Linux and Windows"
  exit 1
fi

report command-line-tools "Command Line Tools" running
if xcode-select -p >/dev/null 2>&1; then
  report command-line-tools "Command Line Tools" ok "$(xcode-select -p)"
elif $check; then
  report command-line-tools "Command Line Tools" missing "would ask macOS to install them"
else
  xcode-select --install >/dev/null 2>&1 || true
  report command-line-tools "Command Line Tools" action-required \
    "Finish installing the Command Line Tools in the window macOS opened, then run setup again"
  exit 2
fi

PATH="$HOME/.proto/shims:$HOME/.proto/bin:$HOME/.cargo/bin:$PATH"
export PATH

report toolchain Toolchain running
missing=""
command -v rustup >/dev/null 2>&1 || missing="$missing rustup"
command -v proto >/dev/null 2>&1 || missing="$missing proto"
if $check; then
  if [ -n "$missing" ]; then
    report toolchain Toolchain missing "would install$missing and the pinned Bun and Rust"
    # The rest of the check runs on Bun.
    command -v bun >/dev/null 2>&1 || exit 0
  else
    report toolchain Toolchain ok "rustup and proto are installed"
  fi
else
  if ! command -v rustup >/dev/null 2>&1; then
    # proto installs Rust through rustup. rust-toolchain.toml picks the version.
    curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | quietly sh -s -- -y --default-toolchain none
  fi
  if ! command -v proto >/dev/null 2>&1; then
    version=$(sed -n 's/^proto[[:space:]]*=[[:space:]]*"\(.*\)"$/\1/p' .prototools)
    curl -fsSL https://moonrepo.dev/install/proto.sh > "${TMPDIR:-/tmp}/proto-install.sh"
    quietly bash "${TMPDIR:-/tmp}/proto-install.sh" "$version" --yes
    rm -f "${TMPDIR:-/tmp}/proto-install.sh"
  fi
  quietly proto install
  if [ -n "$missing" ]; then
    report toolchain Toolchain done "installed$missing and the pinned Bun and Rust"
  else
    report toolchain Toolchain ok "the pinned Bun and Rust are installed"
  fi
fi

report dependencies Dependencies running
if $check; then
  if [ -d node_modules ]; then
    report dependencies Dependencies ok "node_modules is installed"
  else
    report dependencies Dependencies missing "would run bun install"
  fi
else
  quietly bun install --frozen-lockfile
  report dependencies Dependencies ok "bun install --frozen-lockfile"
fi

if $check && [ ! -d node_modules ]; then exit 0; fi
exec bun packages/dev/improve/chord/configs/dev/setup/_setup-dev.ts "$@"
