#!/bin/sh
# Sets up a development build of Chord from a fresh clone, on macOS:
#
#   git clone https://github.com/KeyChord/Chord && ./Chord/setup-dev.sh
#
# This part installs what the rest needs: the Command Line Tools, the Bun and Rust versions this
# repository pins (mise.toml), with its own copy of mise, and its dependencies. Then it hands over to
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
      [ -d node_modules ] && exec ./_mise exec -- bun packages/dev/improve/chord/configs/dev/setup/_setup-dev.ts --help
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

report toolchain Toolchain running
# Where _mise puts the mise it downloads.
mise_version=$(sed -n 's/.*{MISE_VERSION:-\([0-9.]*\)}.*/\1/p' _mise)
mise="${MISE_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mise}/bootstrap/mise-$mise_version"
if $check; then
  # The rest of the check runs on Bun.
  if [ ! -x "$mise" ] || [ -n "$(./_mise ls --current --missing 2>/dev/null)" ]; then
    report toolchain Toolchain missing "would install the pinned Bun and Rust"
    exit 0
  fi
  report toolchain Toolchain ok "the pinned Bun and Rust are installed"
else
  # mise refuses the settings in a mise.toml that nobody trusted.
  quietly ./_mise trust --quiet
  quietly ./_mise install --locked
  report toolchain Toolchain ok "the pinned Bun and Rust are installed"
fi

report dependencies Dependencies running
if $check; then
  if [ -d node_modules ]; then
    report dependencies Dependencies ok "node_modules is installed"
  else
    report dependencies Dependencies missing "would run bun install"
  fi
else
  quietly ./_mise exec -- bun install --frozen-lockfile
  report dependencies Dependencies ok "bun install --frozen-lockfile"
fi

if $check && [ ! -d node_modules ]; then exit 0; fi
exec ./_mise exec -- bun packages/dev/improve/chord/configs/dev/setup/_setup-dev.ts "$@"
