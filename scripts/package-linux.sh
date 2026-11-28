#!/usr/bin/env bash
# Linux packages of Rico: a .deb (Debian, Ubuntu, Mint, Pop!_OS…) and an
# .rpm (Fedora, openSUSE, RHEL and the like) for x86_64, with both programs
# (rico and rico-tui), the menu entry and the icon.
#
#   scripts/package-linux.sh                 build and package
#   scripts/package-linux.sh --skip-build    package target/release as it is
#                                            (only right after a release build
#                                            of this commit)
#
# The packages go in target/packages, with their SHA-256 in SHA256SUMS. The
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

skip_build=false
for arg in "$@"; do
    case "$arg" in
        --skip-build) skip_build=true ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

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
rm -f "$out"/rico_*.deb "$out"/rico-*.rpm "$out/SHA256SUMS"
cargo deb --no-build --no-strip --deb-version "$deb_version" --output "$out/" >"$logs/package-deb.log" 2>&1 ||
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
(cd "$out" && sha256sum "$(basename "$deb")" "$(basename "$rpm")" >SHA256SUMS)

echo
echo "Depends (deb): $(dpkg-deb -f "$deb" Depends)"
ls -l "$deb" "$rpm"
cat "$out/SHA256SUMS"
echo "glibc needed: $(objdump -T target/release/rico 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)"
if $ok; then
    echo "LINUX PACKAGES: OK"
else
    echo "LINUX PACKAGES: FAILED"
    exit 1
fi
