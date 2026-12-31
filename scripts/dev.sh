#!/usr/bin/env bash
# One command on every machine: build this system's app, start it on an
# invented library, or capture the shared review screens in light and dark.
#   scripts/dev.sh build
#   scripts/dev.sh run [LIBRARY]
#   scripts/dev.sh shots [--built] [OUT_DIR] [STATE_ID...]
#   scripts/dev.sh try      build, open the picker, search, cite and use the Library, on every system
#   scripts/dev.sh try files [STEP...]    only what the command line does to files here: held open, killed, several at once
#   scripts/dev.sh try --built    run the same checks on the app already built
#   scripts/dev.sh verify [BASE] [--quick] [--dry-run]   check only what changed; --quick leaves out the apps
#   scripts/dev.sh check [rust|tests [NEXTEST_ARGS...]|scripts|native|main [COMMIT]|pull NUMBER|real [--record]|release [zotero|quick-copy|lookups]]
#   scripts/dev.sh check plugin google-docs|obsidian|word [NAME_PATTERN]   rerun against the built debug CLI
#     Default: Rust format, Clippy and tests. Real asks the real Zotero and the real
#     lookup services what the tests take from stand-ins; --record writes down what Zotero answers.
#     CI splits rust into replies and after-replies to upload the Mac replies early.
#     Release does that too, and compares Zotero Quick Copy.
#     Main, on a Mac: test a commit of main, its last one if it has not passed yet.
#   scripts/dev.sh library COUNT [OUT]        write a large invented .bib, messy like a real one
#   scripts/dev.sh package [NOTICES [OUT]]    build and check packages in dist-local/VERSION
#   scripts/dev.sh try ROW pass|fail [NOTE]    record a check done by hand in the real app, with the commit
#   scripts/dev.sh compare [OUT] [SHOTS_ROOT]  what each system did in its try, and its shots, side by side in one page
# Screens land in OUT_DIR/{light,dark}-ID.png on Mac and
# OUT_DIR/{light,dark}/ID.png on Windows and Linux, with the same shared IDs.
# On Linux without GTK 4.22 or libadwaita 1.9, the app builds and runs its checks in a
# GNOME 50 container (native/linux/Containerfile) under Docker.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# The invented library is never looked up online; IBIS_TEST_PROFILE=0 to try lookups.
# Screenshots show the real defaults, still without reaching a server.
if [[ ${1:-} == shots ]]; then export IBIS_TEST_PROFILE="${IBIS_TEST_PROFILE:-shots}"
else export IBIS_TEST_PROFILE="${IBIS_TEST_PROFILE:-1}"; fi

# A push first puts formatting and lock files right. GitHub checks the rest.
if [[ ! ${CI:-} ]] && ! git config core.hooksPath >/dev/null 2>&1; then
  git config core.hooksPath scripts/hooks 2>/dev/null || true
fi

command=${1:-}
shift || true
case "$(uname -s)" in
  Darwin) system=mac ;;
  Linux) system=linux ;;
  MINGW* | MSYS* | CYGWIN*) system=windows; export PYTHON="${PYTHON:-python}" ;;
  *) echo "Unknown system: $(uname -s)" >&2; exit 2 ;;
esac

# The tests never open the person's own library, whatever `run` was asked to do.
if [[ $command == check || $command == verify ]]; then unset IBIS_OWN_LIBRARY; fi

# A profile of this checkout's own, which `run` keeps between builds. A test
# build refuses the person's own library unless IBIS_OWN_LIBRARY=1 asks for it.
if [[ ! ${IBIS_CONFIG_DIR:-} && ${IBIS_OWN_LIBRARY:-} != 1 ]]; then
  IBIS_CONFIG_DIR=$PWD/.test-profile
  if [[ $command == run ]]; then
    IBIS_CONFIG_DIR=$PWD/.local/test-profile
    mkdir -p "$PWD/.local"
    # Never adopt an existing profile, even at our usual path.
    if (umask 077 && mkdir "$IBIS_CONFIG_DIR") 2>/dev/null; then
      touch "$IBIS_CONFIG_DIR/.ibis-test-profile"
    fi
  fi
  # Ibis passes over a path that Windows does not call absolute.
  if [[ $system == windows ]]; then IBIS_CONFIG_DIR=$(cygpath -m "$IBIS_CONFIG_DIR"); fi
  export IBIS_CONFIG_DIR
fi

# What the tests need and a new checkout or a cloud machine may lack.
test_tools() {
  # Plugin tests need a current Node. The cloud has one beside an older default.
  if [[ -d /opt/node24/bin && $(node -v 2>/dev/null) == v2[0-3].* ]]; then PATH=/opt/node24/bin:$PATH; fi
  if [[ ! ${IBIS_PDFIUM:-} ]]; then
    local folder library build
    build=$(sed -n 's/.*"build": "\(.*\)".*/\1/p' scripts/pdfium.json)
    folder=${CARGO_TARGET_DIR:-$PWD/target}/pdfium-$build
    find_library() { find "$folder" -maxdepth 1 -name '*pdfium.*' -type f; }
    if [[ ${1:-} == plugin && ! -d $folder ]]; then return; fi
    mkdir -p "$folder"
    library=$(find_library)
    if [[ ! $library && ${1:-} != plugin ]] && "${PYTHON:-python3}" scripts/pdfium.py --output "$folder" >&2; then library=$(find_library); fi
    if [[ $library && $system == windows ]]; then library=$(cygpath -w "$library"); fi
    if [[ $library ]]; then export IBIS_PDFIUM=$library; fi
  fi
  if [[ $system == linux && ! ${XDG_RUNTIME_DIR:-} ]]; then
    export XDG_RUNTIME_DIR=/tmp/ibis-run-$UID
    mkdir -p -m 700 "$XDG_RUNTIME_DIR"
  fi
}

if [[ $command == package ]]; then exec bash scripts/package.sh "$system" "$@"; fi
if [[ $command == verify ]]; then
  # Plans and pushes run no tests. A fresh checkout can do both offline.
  case " $* " in
    *" --push "*|*" --dry-run "*|*" --needs-macos "*|*" --needs-swift "*) ;;
    *) test_tools ;;
  esac
  exec "${PYTHON:-python3}" scripts/verify.py "$@"
fi
if [[ $command == check ]]; then test_tools "${1:-}"; fi
if [[ $command == library ]]; then exec "${PYTHON:-python3}" scripts/library.py "$@"; fi
if [[ $command == try && ${2:-} =~ ^(pass|fail)$ ]]; then exec "${PYTHON:-python3}" scripts/native_check.py "$@"; fi
if [[ $command == compare ]]; then exec "${PYTHON:-python3}" scripts/compare-shots.py "$@"; fi
library=fixtures/website/sample.bib

# For tests this builds with --no-run, then gives up the turn before running them.
serial() { bash scripts/serial.sh "$@"; }

if [[ $command == check ]]; then
  suite=${1:-rust}
  shift || true
  case "$suite" in
    plugin) exec "${PYTHON:-python3}" scripts/native_check.py plugin "$@" ;;
    rust|replies|after-replies|tests)
      replies='(binary_id(=ibis::daemon) and test(=shell_replies_are_captured_for_the_shells))'
      if [[ $suite == rust || $suite == replies ]]; then
        cargo fmt --all --check
      fi
      if [[ $suite == after-replies ]]; then
        # Limit Cargo as well as Nextest on the two integration jobs. Other
        # crates also have a test named "all", so match the full binary id.
        # Quick check covers everything else, including new test programs.
        part=${IBIS_TEST_PART:-all}
        cli='(binary_id(=ibis::all) or binary_id(=ibis::writer))'
        daemon='binary_id(=ibis::daemon)'
        case "$part" in
          all)         selection='' ;;
          rust)        selection="not ($cli or $daemon)" ;;
          rust-cli)    selection=$cli ;;
          rust-daemon) selection=$daemon ;;
          *) echo "Unknown Rust test part: $part" >&2; exit 2 ;;
        esac
        set -- -E "!$replies${selection:+ and ($selection)}" "$@"
        case "$part" in
          rust-cli)    set -- --test all --test writer "$@" ;;
          rust-daemon) set -- --test daemon "$@" ;;
          *) serial cargo clippy --all-targets --locked -- -D warnings ;;
        esac
      elif [[ $suite == replies ]]; then
        # Publish replies before compiling unrelated test programs. The
        # after-replies filter excludes this exact test in this binary only.
        set -- --test daemon --fail-fast -E "$replies"
      elif [[ $suite == rust ]]; then
        serial cargo clippy --all-targets --locked -- -D warnings
      fi
      case " $* " in
        *" --no-run "*|*" --no-fail-fast "*|*" --fail-fast "*|*" --max-fail "*|*" --max-fail="*) ;;
        *) set -- --no-fail-fast "$@" ;;
      esac
      exec bash scripts/serial.sh cargo nextest run --locked "$@" ;;
    scripts)
      if [[ ${1:-} != --no-gen ]]; then serial node scripts/gen.mjs --check; fi
      # Run one Python file at a time alongside Node. Keep their output separate.
      node_log=$(mktemp)
      trap 'rm -f "$node_log"' EXIT
      node --test scripts/*.test.mjs >"$node_log" 2>&1 &
      node_pid=$!
      status=0
      for test in scripts/*.test.py; do
        echo "== $test =="
        "${PYTHON:-python3}" -B "$test" 2>&1 || status=1
      done
      wait "$node_pid" || status=1
      echo "== node --test scripts/*.test.mjs =="
      cat "$node_log"
      exit "$status" ;;
    main) exec bash scripts/check-main.sh "$@" ;;
    pull) exec bash scripts/check-main.sh pull "$@" ;;
    real|release)
      part=all
      if [[ ${1:-} == --record ]]; then export IBIS_RECORD=1
      elif [[ $suite == release ]]; then part=${1:-all}; fi
      case "$part" in
        all) "${PYTHON:-python3}" scripts/tried.py ;;
        zotero|quick-copy|lookups) ;;
        *) echo "Unknown release check: $part" >&2; exit 2 ;;
      esac
      if [[ $part == all || $part == zotero ]]; then
        "${PYTHON:-python3}" scripts/zotero.py "${PYTHON:-python3}" scripts/build_turn.py \
          cargo test --quiet --locked -p ibis-engine --lib what_the_zotero_app_answers
      fi
      if [[ $suite == release && ( $part == all || $part == quick-copy ) ]]; then
        serial cargo test --quiet --locked -p ibis --test zotero_quick_copy -- --ignored
      fi
      if [[ $part == all || $part == lookups ]]; then
        serial cargo build --quiet --locked -p ibis
        exec "${PYTHON:-python3}" scripts/lookups.py "${CARGO_TARGET_DIR:-target}/debug/ibis"
      fi
      exit 0 ;;
    native) ;;
    *) echo 'Expected rust, replies, after-replies, tests, scripts, native, main, pull, real or release.' >&2; exit 2 ;;
  esac
fi

# Read the executable path from the build that produced it.
cargo_executable() {
  local binary=$1
  shift
  serial cargo build --locked --message-format=json-render-diagnostics "$@" | "${PYTHON:-python3}" -X utf8 -c '
import json
import sys

paths = [message["executable"] for line in sys.stdin
         if (message := json.loads(line)).get("executable")
         and message["target"]["name"] == sys.argv[1]]
if len(paths) != 1:
    sys.exit(f"Expected one Cargo executable for {sys.argv[1]}, got {len(paths)}")
print(paths[0])
' "$binary"
}

build_gtk() {
  # GTK starts the CLI next to itself.
  if [[ $built == true ]]; then
    local target
    target=$(cargo metadata --locked --offline --no-deps --format-version 1 --manifest-path native/linux/Cargo.toml |
      "${PYTHON:-python3}" -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') || return
    if [[ ! -x $target/debug/ibis-gtk || ! -x $target/debug/ibis ]]; then
      echo "Missing GNOME app. Run scripts/dev.sh build first." >&2; return 1
    fi
    printf '%s\n' "$target/debug/ibis-gtk"
    return
  fi
  local packages=(-p ibis)
  if [[ $command == build || $command == try ]]; then packages+=(-p ibis-gen); fi
  serial cargo build --locked "${packages[@]}" >&2 || return
  cargo_executable ibis-gtk --manifest-path native/linux/Cargo.toml
}

# Run a command on a display of its own. Portals started there must not find
# the desktop this shell belongs to.
off_desktop() {
  env -u WAYLAND_DISPLAY -u GNOME_SETUP_DISPLAY -u XDG_CURRENT_DESKTOP -u XDG_SESSION_TYPE \
    -u XDG_SESSION_DESKTOP -u DESKTOP_SESSION xvfb-run -a "$@"
}

# Run a command in the GNOME 50 container with the repository, the Rust
# toolchain and the proxy of the host. The app builds into its own target.
gnome() {
  docker info >/dev/null 2>&1 || { sudo -n dockerd >/tmp/dockerd.log 2>&1 & sleep 3; }
  if ! docker image inspect ibis-gnome50 >/dev/null 2>&1; then
    context=$(mktemp -d); cp native/linux/Containerfile "$context/Dockerfile"
    cp "${SSL_CERT_FILE:-/dev/null}" "$context/ca.crt" 2>/dev/null || : >"$context/ca.crt"
    docker build -q --network host --build-arg https_proxy="${HTTPS_PROXY:-}" -t ibis-gnome50 "$context"
    rm -rf "$context"
  fi
  # Share the host's queue. The container takes turns only for compilation.
  "${PYTHON:-python3}" scripts/build_turn.py --gnome --rm --init --network host \
    -e HTTPS_PROXY -e https_proxy="${HTTPS_PROXY:-}" -e LC_ALL=C.UTF-8 -e IBIS_TEST_PROFILE \
    -e IBIS_REVISION="$(git describe --always --dirty '--exclude=*')" \
    -e PATH=/root/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    -e CARGO_TARGET_DIR=/work/target/gnome50 -e CARGO_PROFILE_DEV_DEBUG=0 -e CARGO_BUILD_JOBS \
    ${IBIS_BUNDLE_VERSION:+-e IBIS_BUNDLE_VERSION} \
    ${SSL_CERT_FILE:+-e CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt} \
    -v "${CARGO_HOME:-$HOME/.cargo}:/root/.cargo" -v "${RUSTUP_HOME:-$HOME/.rustup}:/root/.rustup" \
    -v "$PWD:/work" -w /work ibis-gnome50 "$@"
}
if [[ $command == try && ${1:-} == files ]]; then
  shift
  ibis=$(cargo_executable ibis -p ibis)
  exec "${PYTHON:-python3}" -B scripts/files_try.py "$ibis" "$@"
fi
if [[ $system == linux && $command =~ ^(run|check|build|shots|try)$ ]] &&
    ! pkg-config --exists 'gtk4 >= 4.22' 'libadwaita-1 >= 1.9' 2>/dev/null; then
  if ! command -v docker >/dev/null; then
    echo "The Linux app needs GTK 4.22 and libadwaita 1.9 or later. See GUIDE.md or use nix develop." >&2
    exit 2
  fi
  case "$command" in
    run) echo "No display in the container: use shots or try." >&2; exit 2 ;;
    check) gnome bash scripts/dev.sh check native "$@"; exit ;;
    build|shots|try) gnome bash scripts/dev.sh "$command" "$@"; exit ;;
  esac
fi
# The try of the app, and then what its own command line does to files, also after the app failed.
and_files() {
  local ibis=$1 failed=0
  shift
  "$@" || failed=$?
  "${PYTHON:-python3}" -B scripts/files_try.py "$ibis" || failed=$?
  return "$failed"
}
bundle=target/winui-picker
# With ./ in front, or Windows does not find a path with forward slashes.
windows_app=./$bundle/IbisPicker.exe

# Parse after container dispatch so the same flag reaches GNOME inside Docker.
built=false
if [[ $command =~ ^(try|shots)$ && ${1:-} == --built ]]; then
  shift
  built=true
  if [[ $command == try && $# != 0 ]]; then echo 'Usage: scripts/dev.sh try --built' >&2; exit 2; fi
fi

case "$system:$command" in
  mac:build) exec bash scripts/native-macos.sh build ;;
  mac:check) exec bash scripts/native-macos.sh test "$@" ;;
  mac:run) exec bash scripts/native-macos.sh run --file "${1:-$library}" --show ;;
  mac:shots) out=${1:-.local/shots/mac}; shift || true
    only=(); if [[ $built == true ]]; then only+=(--built); fi
    for id in "$@"; do only+=(--only "$id"); done
    exec bash scripts/native-macos.sh shots "$out" ${only[@]+"${only[@]}"} ;;
  mac:try)
    if [[ $built == false ]]; then bash scripts/native-macos.sh build; fi
    if [[ ! -x target/native-macos/Ibis.app/Contents/MacOS/IbisNative ]]; then
      echo "Missing Mac app. Run scripts/dev.sh build first." >&2; exit 1
    fi
    and_files target/native-macos/Ibis.app/Contents/MacOS/ibis \
      python3 scripts/smoke-native.py --app target/native-macos/Ibis.app --output .local/try/mac.json "$@" ;;

  linux:build) build_gtk >/dev/null ;;
  linux:run) gtk=$(build_gtk)
    exec "$gtk" "${1:-$library}" ;;
  linux:shots) out=${1:-.local/shots/linux}; shift || true
    gtk=$(build_gtk)
    off_desktop -s '-screen 0 1600x1000x24' dbus-run-session -- "${PYTHON:-python3}" native/linux/shots.py "$gtk" "$out" ${1:+--only "$@"} ;;
  linux:check|linux:try)
    # CI runs the app and search provider while Quick check records the replies.
    # A local check always records its own, even when an old capture is present.
    if [[ $command == check && ${1:-} != --skip-shell-replies ]]; then
      if [[ ${1:-} != --replay-shell-replies || ${IBIS_GTK_REPLIES:-} != success || ! -s target/shell-replies/settings-read.json ]]; then
        serial cargo test --locked -p ibis --test daemon shell_replies_are_captured_for_the_shells -- --exact
      fi
      profile=$(mktemp -d)
      touch "$profile/.ibis-test-profile"
      trap 'rm -rf "$profile"' EXIT
      GDK_BACKEND=x11 IBIS_CONFIG_DIR="$profile" \
        off_desktop dbus-run-session -- bash scripts/serial.sh cargo test --locked --manifest-path native/linux/Cargo.toml \
          --bin ibis-gtk -- --include-ignored --test-threads=1 \
          --skip system_search::tests::providers_forward_exact_selections
      rm -rf "$profile"
      trap - EXIT
      if [[ ${1:-} == --replay-shell-replies ]]; then exit 0; fi
    fi
    test_tools
    gtk=$(build_gtk)
    # This provider test runs twice beside its own CLI, profile and mock launcher.
    if [[ $command == check ]]; then bash native/linux/search/check.sh; fi
    app=(off_desktop dbus-run-session -- "${PYTHON:-python3}" native/linux/check-picker.py "$gtk")
    if [[ $command == check ]]; then "${app[@]}"; exit; fi
    gen="$(dirname "$gtk")/ibis-gen"
    [[ -x $gen ]] || { echo "Missing ibis-gen. Run scripts/dev.sh build first." >&2; exit 1; }
    app+=(--gen "$gen")
    if [[ -n ${1:-} ]]; then "${app[@]}" --only "$1"; exit; fi
    and_files "$(dirname "$gtk")/ibis" "${app[@]}" ;;

  windows:build)
    ibis=$(cargo_executable ibis -p ibis -p ibis-native-ffi -p ibis-gen)
    ibis=$(cygpath -u "$ibis")
    rust_bin=$(dirname "$ibis")
    node scripts/gen.mjs --native "$(cygpath -m "$rust_bin/ibis-gen.exe")"
    serial dotnet build native/windows/IbisPicker -p:Platform=x64 --output "$bundle"
    "$PYTHON" scripts/pdfium.py win-x64 --output "$bundle"
    exec cp "$rust_bin"/{ibis.exe,ibis_native_ffi.dll,IbisOCR.exe} "$bundle" ;;
  windows:run) bash scripts/dev.sh build
    exec "$windows_app" ;;
  windows:shots) out=${1:-.local/shots/windows}; shift || true
    exec python native/windows/qualification/shots.py "$windows_app" "$out" ${1:+--only "$@"} ;;
  windows:try)
    if [[ $built == true ]]; then
      if [[ ! -f $windows_app ]]; then
        echo "Missing $windows_app. Run scripts/dev.sh build first." >&2
        exit 1
      fi
    else
      set -- "$(cygpath -w "$BASH")" "$@"
    fi
    and_files $bundle/ibis.exe \
      "$PYTHON" -B scripts/kept_clipboard.py "$PYTHON" -B native/windows/qualification/check-home.py "$windows_app" --try "$@" ;;
  windows:check)
    bash scripts/dev.sh build
    serial dotnet run --project native/windows/ContractTests
    exec python -c '
import subprocess, sys
for check in ("tray-menu", "picker-commands"):
    # A window program has no error output of its own unless it is given one.
    done = subprocess.run([sys.argv[1], "--check-" + check], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30)
    if done.returncode:
        print(done.stdout.decode("utf-8", "replace"))
        sys.exit(f"--check-{check} failed with exit code {done.returncode}")
' "$windows_app" ;;

  *) sed -n '2,/^# Screens/{ /^# Screens/d; s/^# \{0,1\}//p; }' "$0" >&2; exit 2 ;;
esac
