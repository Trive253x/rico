#!/usr/bin/env bash
# Linux packages of Rico: a .deb (Debian, Ubuntu, Mint, Pop!_OS…) and an
# .rpm (Fedora, openSUSE, RHEL and the like) for x86_64, with both programs
# (rico and rico-tui), the menu entry and the icon.
#
#   scripts/package-linux.sh                 build and package
#   scripts/package-linux.sh --skip-build    package target/release as it is
#                                            (only right after a release build
#                                            of this commit)
#   scripts/package-linux.sh --upload TAG    then attach them to the GitHub
#                                            release TAG (already published,
#                                            e.g. by scripts\ci-local.ps1 on
#                                            the PC), from main at that tag
#
# --upload needs a GitHub CLI that can upload files: not in cloud sessions,
# where GitHub only takes JSON. There, build at the tag with
# RICO_PRERELEASE set as the tag says, then upload target/packages from the
# PC: gh release upload TAG <the .deb> <the .rpm> SHA256SUMS-linux.txt
#
# The packages go in target/packages, with their SHA-256 in
# SHA256SUMS-linux.txt. The
# two tools are installed on first use with `cargo install --locked` at a
# pinned version (build tools, not dependencies of the program):
# cargo-deb and cargo-generate-rpm. What goes in the packages is described
# in Cargo.toml ([package.metadata.deb] and [package.metadata.generate-rpm]).
#
# The programs need the C library (glibc) of the system they are built on or
# newer: build on the oldest distribution to support. Candidates
# (RICO_PRERELEASE=rc.N) carry the suffix in the package version
# (0.20.0~rc.1 for dpkg, 0.20.0-0.rc.1 for rpm), so the final release counts
# as newer. The last line is "LINUX PACKAGES: OK" or "LINUX PACKAGES: FAILED".

set -u
cd "$(dirname "$0")/.." || exit 2
REPO=Trive253x/rico

skip_build=false
upload=
while [ $# -gt 0 ]; do
    case "$1" in
        --skip-build) skip_build=true ;;
        --upload)
            upload=${2:-}
            [ -n "$upload" ] || { echo "--upload needs a tag (v0.x.y or v0.x.y-rc.N)" >&2; exit 2; }
            shift
            ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

# Uploading: the packages must be built from the commit of the tag, and a
# candidate's tag gives its suffix (v0.20.0-rc.3 -> rc.3).
if [ -n "$upload" ]; then
    [[ "$upload" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$ ]] || { echo "not a release tag: $upload" >&2; exit 2; }
    command -v gh >/dev/null || { echo "GitHub CLI (gh) not installed" >&2; exit 2; }
    # REST only (works where GraphQL is not available, like cloud sessions).
    release_id=$(gh api "repos/$REPO/releases/tags/$upload" --jq .id 2>/dev/null) ||
        { echo "release $upload not found (or gh cannot reach GitHub)" >&2; exit 2; }
    # Only this tag: fetching all of them stops at the first local tag that
    # differs from GitHub's (e.g. an old moved tag).
    git fetch -q origin "refs/tags/$upload:refs/tags/$upload" ||
        { echo "cannot fetch the tag $upload" >&2; exit 2; }
    if [ "$(git rev-parse HEAD)" != "$(git rev-parse "$upload^{commit}" 2>/dev/null)" ]; then
        echo "HEAD is not $upload: check out the tag's commit first" >&2
        exit 2
    fi
    [ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "uncommitted changes" >&2; exit 2; }
    tag_version=${upload#v}
    case "$tag_version" in
        *-rc.*) export RICO_PRERELEASE=${tag_version##*-} ;;
        *) unset RICO_PRERELEASE ;;
    esac
    $skip_build && { echo "--upload builds the programs itself (no --skip-build)" >&2; exit 2; }
fi

CARGO_DEB_VERSION=3.8.0
CARGO_RPM_VERSION=0.21.1

out=target/packages
logs=target/ci-local
mkdir -p "$out" "$logs"
version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
pre=${RICO_PRERELEASE:-}
ok=true

failed() {
    echo "$1 FAILED: see $2" >&2
    echo "LINUX PACKAGES: FAILED"
    exit 1
}

# Tools, at a pinned version.
need_tool() {
    local bin=$1 crate=$2 ver=$3
    if ! "$bin" --version 2>/dev/null | grep -q "$ver"; then
        echo "==> installing $crate $ver"
        cargo install --locked "$crate" --version "$ver" >"$logs/install-$crate.log" 2>&1 ||
            failed "installing $crate" "$logs/install-$crate.log"
    fi
}
need_tool cargo-deb cargo-deb "$CARGO_DEB_VERSION"
need_tool cargo-generate-rpm cargo-generate-rpm "$CARGO_RPM_VERSION"

# 1. Programs
if ! $skip_build; then
    echo "==> build"
    cargo build --release --locked --bin rico --bin rico-tui >"$logs/package-build.log" 2>&1 ||
        failed build "$logs/package-build.log"
fi
for bin in rico rico-tui; do
    [ -x "target/release/$bin" ] || failed "target/release/$bin missing" "$logs/package-build.log"
done

# 2. .deb (dpkg-shlibdeps finds the linked libraries).
deb_version=$version
[ -n "$pre" ] && deb_version="$version~$pre"
echo "==> deb $deb_version"
rm -f "$out"/rico_*.deb "$out"/rico-*.rpm "$out"/SHA256SUMS*
# The file name has no "~" (GitHub turns it into "." when uploading, and the
# name would no longer match SHA256SUMS-linux.txt): 0.20.0-rc.1 in the name,
# 0.20.0~rc.1 inside the package, where dpkg orders the versions.
deb_file="rico_${version}${pre:+-$pre}_amd64.deb"
cargo deb --no-build --no-strip --deb-version "$deb_version" --output "$out/$deb_file" >"$logs/package-deb.log" 2>&1 ||
    failed deb "$logs/package-deb.log"

# 3. .rpm (its own reading of the linked libraries: no rpmbuild needed).
rpm_args=()
[ -n "$pre" ] && rpm_args=(--set-metadata "release = \"0.$pre\"")
echo "==> rpm $version${pre:+ ($pre)}"
cargo generate-rpm --target-dir target "${rpm_args[@]}" --output "$out/" >"$logs/package-rpm.log" 2>&1 ||
    failed rpm "$logs/package-rpm.log"

# 4. Checks: what is inside, and the checksums.
deb=$(ls "$out"/rico_*.deb 2>/dev/null | head -1)
rpm=$(ls "$out"/rico-*.rpm 2>/dev/null | head -1)
[ -n "$deb" ] && [ -n "$rpm" ] || failed "packages missing" "$out"
deb_files=$(dpkg-deb -c "$deb" | awk '{print $NF}')
for f in usr/bin/rico usr/bin/rico-tui usr/share/applications/rico.desktop \
    usr/share/icons/hicolor/256x256/apps/rico.png; do
    grep -qx "\./$f" <<<"$deb_files" || { echo "deb: $f missing" >&2; ok=false; }
done
if command -v rpm >/dev/null; then
    rpm_files=$(rpm -qlp "$rpm" 2>/dev/null)
    for f in /usr/bin/rico /usr/bin/rico-tui /usr/share/applications/rico.desktop; do
        grep -qx "$f" <<<"$rpm_files" || { echo "rpm: $f missing" >&2; ok=false; }
    done
else
    echo "rpm: contents not checked (no rpm command)"
fi
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate packaging/linux/rico.desktop || ok=false
fi
(cd "$out" && sha256sum "$(basename "$deb")" "$(basename "$rpm")" >SHA256SUMS-linux.txt)

echo
echo "Depends (deb): $(dpkg-deb -f "$deb" Depends)"
ls -l "$deb" "$rpm"
cat "$out/SHA256SUMS-linux.txt"
echo "glibc needed: $(objdump -T target/release/rico 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)"
# 5. Attached to the release (never replacing a file already there).
if $ok && [ -n "$upload" ]; then
    echo "==> upload to $upload"
    existing=$(gh api "repos/$REPO/releases/$release_id/assets" --paginate --jq '.[].name')
    : >"$logs/package-upload.log"
    for f in "$deb" "$rpm" "$out/SHA256SUMS-linux.txt"; do
        name=$(basename "$f")
        if grep -qxF "$name" <<<"$existing"; then
            echo "upload: $name is already in $upload (not replaced)" >&2
            ok=false
            continue
        fi
        if ! gh api --method POST -H "Content-Type: application/octet-stream" \
            "https://uploads.github.com/repos/$REPO/releases/$release_id/assets?name=$name" \
            --input "$f" >>"$logs/package-upload.log" 2>&1; then
            echo "upload of $name FAILED: see $logs/package-upload.log" >&2
            ok=false
        fi
    done
    $ok && echo "attached to https://github.com/$REPO/releases/tag/$upload"
fi

if $ok; then
    echo "LINUX PACKAGES: OK"
else
    echo "LINUX PACKAGES: FAILED"
    exit 1
fi
