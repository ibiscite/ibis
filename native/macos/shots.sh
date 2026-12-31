#!/usr/bin/env bash
# Review the Mac app in an isolated profile. Only the build step needs signing tools.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
app="$root/target/native-macos/Ibis.app"
source scripts/macos-install.sh
built=false
out='' only='' before='' all_states=false skip_contrast=false
while [[ $# -gt 0 ]]; do
  case "$1" in
    --built) built=true; shift ;;
    --all) all_states=true; shift ;;
    --skip-contrast) skip_contrast=true; shift ;;
    --only|--before)
      [[ $# -ge 2 && -n "$2" && "$2" != -* ]] || { printf 'Provide a value for %s.\n' "$1" >&2; exit 2; }
      if [[ "$1" == --only ]]; then only+="$2"$'\n'; else before=$2; fi
      shift 2
      ;;
    -*) printf 'Unknown shots option: %s\n' "$1" >&2; exit 2 ;;
    *)
      [[ -z "$out" ]] || { echo 'Provide one gallery directory.' >&2; exit 2; }
      out=$1
      shift
      ;;
  esac
done
out=${out:-"$root/target/native-macos/shots"}
if [[ -n "$before" ]]; then before=$(git rev-parse --verify --end-of-options "$before^{commit}"); fi

if [[ $built == false ]]; then bash scripts/native-macos.sh build; fi
if [[ ! -x "$app/Contents/MacOS/IbisNative" || ! -x "$app/Contents/MacOS/ibis" ]]; then
  echo "Missing Mac app. Run scripts/dev.sh build first." >&2
  exit 1
fi

mkdir -p "$out"
out=$(cd "$out" && pwd)
config=$(mktemp -d "$(dirname "$app")/review.XXXXXX")
mkdir -p "$config/contrast-regions" "$config/list"
touch "$config/list/.ibis-test-profile"
pid='' baseline=''
cleanup_shots() {
  if [[ -n "$pid" ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  "$lsregister" -u "$app" 2>/dev/null || true
  if [[ -n "$baseline" ]]; then
    "$lsregister" -u "$baseline/target/native-macos/Ibis.app" 2>/dev/null || true
    git worktree remove --force "$baseline" || true
  fi
  rm -rf -- "$config"
}
trap 'cleanup_shots' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

manifest() {
  local deadline=$((SECONDS + 15)) result=0
  local scenarios=''
  if [[ "$1" == "$app" ]]; then scenarios="$review_scenarios"; fi
  IBIS_CONFIG_DIR="$config/list" IBIS_REVIEW_SCENARIOS="$scenarios" "$1/Contents/MacOS/IbisNative" --list-review-states > "$2" &
  pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    if (( SECONDS >= deadline )); then
      printf 'Timed out listing review states from %s.\n' "$1" >&2
      kill -KILL "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
      pid=''
      exit 1
    fi
    sleep 0.1
  done
  wait "$pid" || result=$?
  pid=''
  if (( result != 0 )) || [[ ! -s "$2" ]]; then
    printf 'The app did not list its review states from %s.\n' "$1" >&2
    exit 1
  fi
}

idle() { ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {print int($NF / 1000000000)}'; }

capture_shots() {
  local bundle=$1 library=$2 states=$3 destination=$4
  local state _surface fixture capture _code _name display appearance profile picture kind place
  local args=()
  mkdir -p "$destination"
  while IFS=$'\t' read -r state _surface fixture capture _code _name display; do
    for appearance in light dark; do
      # The picker takes keys without activating. Give the person time to stop typing.
      for _ in $(seq 60); do (( $(idle) >= 3 )) && break; sleep 1; done
      profile=$(mktemp -d "$config/shot.XXXXXX")
      touch "$profile/.ibis-test-profile"
      # Keep OCR fixtures in English, including the mirrored layout.
      # IBIS_SHOT_LANGUAGE (such as zh-Hans or ar) shoots another language to review it.
      args=(--state "$state" --appearance "$appearance" -AppleLanguages "(${IBIS_SHOT_LANGUAGE:-en})")
      case "$fixture" in
        library)
          args+=(--file "$library")
          if [[ "$_surface" == picker || "$state" == home-bibliography ]]; then
            IBIS_CONFIG_DIR="$profile" IBIS_TEST_PROFILE=1 "$bundle/Contents/MacOS/ibis" settings set output "$review_format" >/dev/null
          fi
          if [[ "$state" == citation-verification* ]]; then
            IBIS_CONFIG_DIR="$profile" IBIS_TEST_PROFILE=1 "$bundle/Contents/MacOS/ibis" settings set online_actions false >/dev/null
          fi
          if [[ "$state" == home-bibliography ]]; then
            IBIS_CONFIG_DIR="$profile" IBIS_TEST_PROFILE=1 python3 "$root/scripts/review_citations.py" "$bundle/Contents/MacOS/ibis" "$library"
          fi
          ;;
        pdf) args+=(--file "$root/fixtures/native-macos/Tidal Notebook.bib");;
        checkLibrary)
          cp "$root/fixtures/check-library.bib" "$profile/check-library.bib"
          IBIS_CONFIG_DIR="$profile" "$bundle/Contents/MacOS/ibis" settings set online_actions false >/dev/null
          args+=(--file "$profile/check-library.bib")
          ;;
        reviewChanges)
          cp "$root/fixtures/review-changes.bib" "$profile/Field Notes.bib"
          args+=(--file "$profile/Field Notes.bib")
          ;;
        none) ;;
        missing) args+=(--file "$config/Missing.csljson");;
        unreadable) args+=(--file "$config/Unreadable.csljson");;
        blockedProfile)
          # Block the settings directory inside the marked profile.
          touch "$profile/com.ibiscite.ibis.native"
          ;;
        *) printf 'Unknown fixture for %s: %s\n' "$state" "$fixture" >&2; exit 1;;
      esac
      case "${display:-standard}" in
        standard) ;;
        increase-contrast) args+=(-increaseContrast YES);;
        right-to-left) args+=(-AppleTextDirection YES -NSForceRightToLeftWritingDirection YES);;
        differentiate) args+=(-differentiateWithoutColor YES);;
        reduce-transparency) args+=(-reduceTransparency YES);;
        *) printf 'Unknown display variant for %s: %s\n' "$state" "$display" >&2; exit 1;;
      esac
      picture="$destination/$appearance-$state.png"
      rm -f -- "$picture"
      local scenarios=''
      if [[ "$bundle" == "$app" ]]; then scenarios="$review_scenarios"; fi
      IBIS_CONFIG_DIR="$profile" IBIS_TEST_PROFILE=1 IBIS_REVIEW_SCENARIOS="${scenarios:-}" "$bundle/Contents/MacOS/IbisNative" "${args[@]}" >"$profile/run.log" 2>"$profile/error.log" &
      pid=$!
      for _ in $(seq 450); do
        grep -q '^ready ' "$profile/run.log" && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.2
      done
      read -r kind place <<< "$(awk '/^ready / {print $2, $3; exit}' "$profile/run.log")"
      if [[ "$capture" == rect && "$kind" == rect && -n "$place" ]]; then
        screencapture -o -x -R "$place" "$picture" || status=1
      elif [[ "$capture" == window && "$kind" =~ ^[0-9]+$ ]]; then
        screencapture -o -x -l "$kind" "$picture" || status=1
      else
        printf 'No %s capture for %s (%s).\n' "$capture" "$state" "$appearance" >&2
        cat "$profile/error.log" >&2
        status=1
      fi
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
      pid=
      grep -E '^(columns|geometry) ' "$profile/error.log" >&2 || true
      if [[ ! -s "$picture" ]]; then
        status=1
      elif [[ "$bundle" == "$app" ]]; then
        awk '/^contrast-region / {print $2}' "$profile/run.log" > "$config/contrast-regions/${picture##*/}"
      fi
    done
  done < "$states"
}

gallery_shot() {
  local state=$1 appearance=$2 prefix=$3 column=$4 missing=$5 width
  local file="$prefix$appearance-$state.png" id="$column-$appearance-$state"
  printf '<figure id="%s"><figcaption><a href="#%s">%s %s</a></figcaption>\n' "$id" "$id" "$column" "$appearance"
  if [[ -s "$out/$file" ]]; then
    width=$(sips -g pixelWidth -g dpiWidth "$out/$file" |
      awk '/pixelWidth:/ { width = $2 } /dpiWidth:/ { dpi = $2 } END {
        if (width <= 0) exit 1
        printf "%.0f", (dpi > 0 ? width * 72 / dpi : width / 2)
      }')
    printf '<a href="%s"><img src="%s" width="%s" alt="%s, %s %s" loading="lazy"></a>\n' \
      "$file" "$file" "$width" "$state" "$column" "$appearance"
  else
    printf '<p>%s</p>\n' "$missing"
  fi
  printf '</figure>\n'
}

gallery() {
  local group name state surface _fixture _capture code _name _display missing
  cat <<'HTML'
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Ibis macOS review gallery</title>
<style>
:root { color-scheme: light dark; font: 16px system-ui; }
body { max-width: 112rem; margin: auto; padding: 1.5rem; }
nav a { margin-right: 1rem; }
section { margin-block: 2rem; }
article { border-top: 1px solid GrayText; padding-bottom: 1rem; }
.row { overflow-x: auto; padding: .25rem; }
.shots { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(14rem, max-content); gap: 1rem; width: max-content; }
figure { margin: 0; min-width: 0; }
figcaption { margin-bottom: .5rem; }
img { display: block; max-width: 100%; height: auto; }
:target { outline: 2px solid Highlight; outline-offset: .25rem; }
</style>
<h1>Ibis macOS review gallery</h1>
HTML
  [[ -z "$before" ]] || printf '<p>Before · <code>%s</code></p>\n' "${before:0:12}"
  printf '<nav aria-label="Surfaces">\n'
  while IFS=$'\t' read -r group name; do
    printf '<a href="#%s">%s</a>\n' "$group" "$name"
  done < "$config/surfaces"
  printf '</nav>\n'
  while IFS=$'\t' read -r group name; do
    printf '<section id="%s"><h2>%s</h2>\n' "$group" "$name"
    while IFS=$'\t' read -r state surface _fixture _capture code _name _display; do
      [[ "$surface" == "$group" ]] || continue
      printf '<article id="%s"><h3><code>%s</code> · %s</h3><div class="row"><div class="shots">\n' "$state" "$code" "$state"
      if [[ -n "$before" ]]; then
        missing='Capture failed'
        if ! awk -F '\t' -v state="$state" '$1 == state { found = 1 } END { exit !found }' "$config/before-selected"; then
          missing='New in this build'
        fi
        gallery_shot "$state" light before/ Before "$missing"
      fi
      gallery_shot "$state" light '' After 'Capture failed'
      if [[ -n "$before" ]]; then gallery_shot "$state" dark before/ Before "$missing"; fi
      gallery_shot "$state" dark '' After 'Capture failed'
      printf '</div></div></article>\n'
    done < "$config/selected"
    printf '</section>\n'
  done < "$config/surfaces"
}

legacy_names() {
  # Read the historical list in the baseline checkout. Current fixture and
  # capture metadata apply to the states with the same names.
  awk '
    /^[[:space:]]*states=\(/ { sub(/^[^(]*\(/, ""); in_list = 1 }
    in_list {
      done = sub(/\).*/, "")
      for (i = 1; i <= NF; i++) print $i
      if (done) exit
    }
  ' "$1"
}

printf '%s\n' 'This invented library is invalid CSL JSON.' > "$config/Unreadable.csljson"
review_scenarios="$root/fixtures/review-scenarios.json"
node -e 'const review = require(process.argv[1]); console.log(review.fixture); console.log(review.format); for (const state of review.scenarios) console.log(state.id)' \
  "$review_scenarios" > "$config/shared"
review="$root/$(head -n 1 "$config/shared")"
review_format=$(sed -n '2p' "$config/shared")
tail -n +3 "$config/shared" > "$config/shared-names"
manifest "$app" "$config/states"
select_states() {
  if [[ -n "$only" ]]; then
    ONLY="$only" awk -F '\t' 'BEGIN { n = split(ENVIRON["ONLY"], names, "\n"); for (i = 1; i < n; i++) wanted[names[i]] = 1 } $1 in wanted' "$1"
  elif [[ "$all_states" == true ]]; then
    cat "$1"
  else
    awk -F '\t' 'NR == FNR { ids[++n] = $1; next } { rows[$1] = $0 } END { for (i = 1; i <= n; i++) if (ids[i] in rows) print rows[ids[i]] }' \
      "$config/shared-names" "$1"
  fi
}
select_states "$config/states" > "$config/selected"
if [[ -z "$only" && "$all_states" == false ]] && [[ $(wc -l < "$config/shared-names") != $(wc -l < "$config/selected") ]]; then
  printf '%s\n' 'A shared review scenario has no Mac capture state.' >&2
  exit 1
fi
if [[ -n "$only" ]]; then
  unknown=$(LC_ALL=C comm -23 <(printf '%s' "$only" | LC_ALL=C sort -u) <(cut -f 1 "$config/selected" | LC_ALL=C sort -u))
  [[ -z "$unknown" ]] || { printf 'Unknown review state:\n%s\n' "$unknown" >&2; exit 2; }
fi
awk -F '\t' 'BEGIN { OFS = FS } !seen[$2]++ { print $2, $6 }' "$config/selected" > "$config/surfaces"
status=0
if [[ -n "$before" ]]; then
  git worktree add --detach "$config/baseline" "$before"
  baseline="$config/baseline"
  before_app="$baseline/target/native-macos/Ibis.app"
  (cd "$baseline" && bash scripts/native-macos.sh build)
  if git -C "$baseline" grep -q -e '--list-review-states' -- native/macos/Sources/IbisNative/App/ReviewState.swift; then
    manifest "$before_app" "$config/before-states"
    select_states "$config/before-states" > "$config/before-selected"
  else
    legacy_names "$baseline/scripts/native-macos.sh" > "$config/legacy-names"
    [[ -s "$config/legacy-names" ]] || { echo 'The baseline has no review state list.' >&2; exit 1; }
    awk -F '\t' 'NR == FNR { old[$1] = 1; next } $1 in old' \
      "$config/legacy-names" "$config/selected" > "$config/before-selected"
  fi
  capture_shots "$before_app" "$baseline/native/macos/Review.csljson" "$config/before-selected" "$config/before"
  mkdir -p "$out/before"
  while IFS=$'\t' read -r state _; do
    for appearance in light dark; do
      file="$appearance-$state.png"
      rm -f -- "$out/before/$file"
      if [[ -s "$config/before/$file" ]]; then cp "$config/before/$file" "$out/before/$file"; fi
    done
  done < "$config/selected"
fi
capture_shots "$app" "$review" "$config/selected" "$out"
pictures=()
while IFS=$'\t' read -r state _; do
  for appearance in light dark; do
    picture="$out/$appearance-$state.png"
    if [[ -s "$picture" ]]; then pictures+=("$picture"); fi
  done
done < "$config/selected"
if [[ "$skip_contrast" == true ]]; then
  printf '%s\n' 'Contrast not checked (--skip-contrast).' >&2
elif [[ -n "${IBIS_PSEUDO_LANGUAGE:-}" ]]; then
  # The contrast check knows the native controls it excuses by their English
  # words, which a pseudo-language rewrites. These shots are for layout.
  printf 'Contrast not checked: %s rewrites the English words it reads.\n' "$IBIS_PSEUDO_LANGUAGE" >&2
else
  bash scripts/serial.sh xcrun swiftc -O scripts/native-macos-contrast.swift -o "$config/contrast"
  "$config/contrast" --regions "$config/contrast-regions" ${pictures[@]+"${pictures[@]}"} || status=1
fi
gallery > "$config/gallery.html"
mv -f -- "$config/gallery.html" "$out/gallery.html"
printf 'Review gallery in %s/gallery.html\n' "$out"
exit "$status"
