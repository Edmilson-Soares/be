#!/bin/sh
# Installs BÊ on Linux and macOS: downloads the compiler of the latest release, checks it, and adds it to the PATH.
#
#   curl -fsSL https://raw.githubusercontent.com/Edmilson-Soares/be/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/Edmilson-Soares/be/main/install.sh | BE_VERSION=0.5.0-beta.1 sh
#   sh install.sh --dir /opt/be/bin     another folder (the default is ~/.be/bin)
#   sh install.sh --no-path             does not change the files of the shell
#   sh install.sh --uninstall
#
# It writes only to that folder and, for the PATH, one line in the files of your shell. To update, run it again.
set -eu

REPO=Edmilson-Soares/be
DIR=${BE_INSTALL:-$HOME/.be/bin}
VERSION=${BE_VERSION:-latest}
MARK="# added by the BÊ installer"
set_path=1
uninstall=0

die() { printf 'error: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case $1 in
    --dir) [ $# -gt 1 ] || die "--dir needs a folder"; DIR=$2; shift ;;
    --no-path) set_path=0 ;;
    --uninstall) uninstall=1 ;;
    *) die "unknown option: $1 (--dir <folder>, --no-path, --uninstall)" ;;
  esac
  shift
done
case $DIR in /*) ;; *) DIR=$PWD/$DIR ;; esac

profiles() {
  for f in "$HOME/.zshrc" "$HOME/.bashrc" "$HOME/.profile"; do
    if [ -f "$f" ]; then echo "$f"; fi
  done
  case ${SHELL:-} in
    */zsh) [ -f "$HOME/.zshrc" ] || echo "$HOME/.zshrc" ;;
    */bash) [ -f "$HOME/.bashrc" ] || echo "$HOME/.bashrc" ;;
  esac
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

if [ "$uninstall" = 1 ]; then
  rm -f "$DIR/be"
  echo "removed $DIR/be"
  profiles | while read -r f; do
    if grep -qsF "$MARK" "$f"; then
      grep -vF "$MARK" "$f" > "$tmp/profile" || true
      cat "$tmp/profile" > "$f"
      echo "removed the PATH line from $f"
    fi
  done
  exit 0
fi

if command -v curl >/dev/null 2>&1; then
  get() { curl -fsSL --proto '=https' "$1" -o "$2"; }
elif command -v wget >/dev/null 2>&1; then
  get() { wget -q "$1" -O "$2"; }
else
  die "curl or wget is needed"
fi

case $(uname -s) in
  Linux) system=linux ;;
  Darwin) system=macos ;;
  *) die "there is no BÊ for $(uname -s); on Windows use install.ps1" ;;
esac
case $(uname -m) in
  x86_64 | amd64) processor=x86_64 ;;
  arm64 | aarch64) processor=arm64 ;;
  *) die "there is no BÊ for the processor $(uname -m)" ;;
esac
# a terminal that runs through Rosetta says x86_64
if [ "$system" = macos ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ]; then processor=arm64; fi

if [ "$VERSION" = latest ]; then
  # the newest one, also if it is a beta
  if get "https://api.github.com/repos/$REPO/releases?per_page=1" "$tmp/releases" 2>/dev/null; then
    VERSION=$(tr ',' '\n' < "$tmp/releases" | sed -n 's/.*"tag_name": *"v\([^"]*\)".*/\1/p' | head -n 1)
  # the API answers a limited number of times to each network; the feed has no limit
  elif get "https://github.com/$REPO/releases.atom" "$tmp/releases"; then
    # it also has the tags whose files are not there yet: the newest one with files
    VERSION=
    for v in $(sed -n 's|.*/releases/tag/v\([0-9A-Za-z.-]*\)".*|\1|p' "$tmp/releases" | head -n 5); do
      if get "https://github.com/$REPO/releases/download/v$v/SHA256SUMS" "$tmp/SHA256SUMS" 2>/dev/null; then VERSION=$v; break; fi
    done
  else
    die "cannot ask GitHub for the latest version: choose one with BE_VERSION"
  fi
  [ -n "$VERSION" ] || die "there is no release yet"
fi
VERSION=${VERSION#v}
case $VERSION in *[!0-9A-Za-z.-]* | "") die "invalid version: $VERSION" ;; esac

name=be-$VERSION-$system-$processor
url=https://github.com/$REPO/releases/download/v$VERSION
echo "downloading BÊ $VERSION for $system $processor"
get "$url/$name.tar.gz" "$tmp/$name.tar.gz" || die "download failed: $url/$name.tar.gz"
get "$url/SHA256SUMS" "$tmp/SHA256SUMS" || die "download failed: $url/SHA256SUMS"
expected=$(awk -v file="$name.tar.gz" '$2 == file || $2 == "*" file { print $1 }' "$tmp/SHA256SUMS")
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$name.tar.gz")
else
  actual=$(shasum -a 256 "$tmp/$name.tar.gz")
fi
actual=${actual%% *}
[ -n "$expected" ] && [ "$expected" = "$actual" ] || die "the file is not the published one (sha256 $actual, expected ${expected:-none})"

tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
be=$tmp/$name/be
"$be" --version >/dev/null 2>"$tmp/problem" || { cat "$tmp/problem" >&2; die "BÊ $VERSION does not run on this system"; }
mkdir -p "$DIR" 2>/dev/null && [ -w "$DIR" ] || die "cannot write to $DIR: choose another folder with --dir"
# a new file and not the old one changed: it may be running
cp "$be" "$DIR/.be.new"
mv -f "$DIR/.be.new" "$DIR/be"
echo "installed $DIR/be ($("$DIR/be" --version))"

command -v cc >/dev/null 2>&1 || command -v gcc >/dev/null 2>&1 || command -v clang >/dev/null 2>&1 || {
  if [ "$system" = macos ]; then how="xcode-select --install"; else how="your package manager, such as: sudo apt install gcc"; fi
  echo "note: 'be run' and 'be build' also need a C compiler: $how"
}

case ":$PATH:" in *":$DIR:"*) echo "try: be --version"; exit 0 ;; esac
if [ "$set_path" = 1 ]; then
  profiles | while read -r f; do
    grep -qsF "$MARK" "$f" || { printf '\nexport PATH="%s:$PATH" %s\n' "$DIR" "$MARK" >> "$f"; echo "added to the PATH in $f"; }
  done
fi
echo "in this terminal, run:  export PATH=\"$DIR:\$PATH\""
echo "then try:  be --version"
