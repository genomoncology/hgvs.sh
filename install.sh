#!/bin/sh
# Install the hgvs command from a verified release folder, HTTPS mirror, or local files.
# An http:// mirror needs --allow-insecure-http, because others on the network could change what comes.
#
#   HGVS_INSTALL_URL=/path/to/release sh install.sh
#   sh install.sh --archive hgvs-0.1.0-linux-x86_64.tar.gz --checksums SHA256SUMS
#
# Installs to ~/.local/bin by default (override with --dir DIR or HGVS_INSTALL_DIR).
# Remove cleanly with: rm -f ~/.local/bin/hgvs
set -eu

main() {
	VERSION=0.1.0
	INSTALL_DIR=${HGVS_INSTALL_DIR:-${HOME:-}/.local/bin}
	ARCHIVE=
	CHECKSUMS=
	ALLOW_HTTP=

	die() {
		printf 'hgvs install: %s\n' "$*" >&2
		exit 1
	}

	usage() {
		echo 'usage: install.sh [--version X.Y.Z] [--dir DIR] [--allow-insecure-http] [--archive FILE --checksums FILE]'
	}

	while [ $# -gt 0 ]; do
		case $1 in
		-V | --version)
			[ $# -ge 2 ] || die '--version requires a value'
			VERSION=${2#v}
			shift 2
			;;
		-d | --dir)
			[ $# -ge 2 ] || die '--dir requires a value'
			INSTALL_DIR=$2
			shift 2
			;;
		--archive)
			[ $# -ge 2 ] || die '--archive requires a value'
			ARCHIVE=$2
			shift 2
			;;
		--checksums)
			[ $# -ge 2 ] || die '--checksums requires a value'
			CHECKSUMS=$2
			shift 2
			;;
		--allow-insecure-http)
			ALLOW_HTTP=1
			shift
			;;
		-h | --help)
			usage
			exit 0
			;;
		*)
			usage >&2
			die "unknown argument: $1"
			;;
		esac
	done

	case $VERSION in
	*[!0-9.]* | .* | *. | *..* | *.*.*.*) die "invalid version: $VERSION (expected X.Y.Z)" ;;
	*.*.*) ;;
	*) die "invalid version: $VERSION (expected X.Y.Z)" ;;
	esac

	if [ -n "$ARCHIVE" ] || [ -n "$CHECKSUMS" ]; then
		[ -n "$ARCHIVE" ] && [ -n "$CHECKSUMS" ] || die '--archive and --checksums must be passed together'
	fi

	OS=$(uname -s)
	ARCH=$(uname -m)
	case "$OS/$ARCH" in
	Linux/x86_64 | Linux/amd64) PLATFORM=linux-x86_64 ;;
	Linux/aarch64 | Linux/arm64) PLATFORM=linux-aarch64 ;;
	Darwin/arm64 | Darwin/aarch64) PLATFORM=darwin-arm64 ;;
	Darwin/x86_64 | Darwin/amd64) PLATFORM=darwin-x86_64 ;;
	*) die "Unsupported platform $OS/$ARCH; supported platforms are linux-x86_64, linux-aarch64, darwin-arm64, and darwin-x86_64." ;;
	esac

	sha256() {
		if command -v sha256sum >/dev/null 2>&1; then
			sha256sum "$1" | awk '{ print tolower($1) }'
		elif command -v shasum >/dev/null 2>&1; then
			shasum -a 256 "$1" | awk '{ print tolower($1) }'
		else
			die 'no SHA-256 tool found: install sha256sum or shasum'
		fi
	}

	work=$(mktemp -d "${TMPDIR:-/tmp}/hgvs-install.XXXXXX")
	stage=
	cleanup() {
		[ -z "$stage" ] || rm -f -- "$stage"
		[ -z "$work" ] || rm -rf -- "$work"
	}
	trap cleanup EXIT
	trap 'cleanup; exit 129' HUP
	trap 'cleanup; exit 130' INT
	trap 'cleanup; exit 143' TERM

	if [ -n "$ARCHIVE" ]; then
		[ -f "$ARCHIVE" ] && [ -r "$ARCHIVE" ] || die "archive not found: $ARCHIVE"
		[ -f "$CHECKSUMS" ] && [ -r "$CHECKSUMS" ] || die "checksums file not found: $CHECKSUMS"
		ASSET=$(basename -- "$ARCHIVE")
		archive_path=$ARCHIVE
		checksums_path=$CHECKSUMS
	else
		ASSET=hgvs-$VERSION-$PLATFORM.tar.gz
		BASE=${HGVS_INSTALL_URL:-https://github.com/genomoncology/hgvs.sh/releases/download/v$VERSION}
		while :; do
			case $BASE in
			*/) BASE=${BASE%/} ;;
			*) break ;;
			esac
		done
		archive_path=$work/$ASSET
		checksums_path=$work/SHA256SUMS
		case $BASE in
		file:///*) BASE=${BASE#file://} ;;
		esac
		PROTOCOLS='=https'
		case $BASE in
		https://* | http://*)
			case $BASE in
			http://*)
				[ -n "$ALLOW_HTTP" ] || die "others on the network could change what comes from $BASE. Use https://, or accept that with --allow-insecure-http"
				PROTOCOLS='=http,https'
				;;
			esac
			command -v curl >/dev/null 2>&1 || die 'curl is required for downloads'
			curl --proto "$PROTOCOLS" --proto-redir "$PROTOCOLS" --tlsv1.2 -fsSL "$BASE/$ASSET" -o "$archive_path" \
				|| die "could not download $BASE/$ASSET"
			curl --proto "$PROTOCOLS" --proto-redir "$PROTOCOLS" --tlsv1.2 -fsSL "$BASE/SHA256SUMS" -o "$checksums_path" \
				|| die 'could not download SHA256SUMS; refusing unverified install'
			;;
		*://*)
			die "only https:// URLs or a local release folder are supported: $BASE"
			;;
		*)
			[ -d "$BASE" ] || die "only https:// URLs or a local release folder are supported: $BASE"
			[ -f "$BASE/$ASSET" ] || die "archive not found in release folder: $BASE/$ASSET"
			[ -f "$BASE/SHA256SUMS" ] || die "SHA256SUMS not found in release folder: $BASE"
			cp -- "$BASE/$ASSET" "$archive_path"
			cp -- "$BASE/SHA256SUMS" "$checksums_path"
			;;
		esac
	fi

	expected=$(awk -v name="$ASSET" '
		{
			file = $2; sub(/^\*/, "", file)
			if (file == name) {
				matches++; hash = $1
				if (NF != 2) bad = 1
			}
		}
		END {
			if (!bad && matches == 1 && hash ~ /^[0-9A-Fa-f]+$/ && length(hash) == 64) print tolower(hash)
		}
	' "$checksums_path")
	[ -n "$expected" ] || die "no unique valid SHA-256 entry for $ASSET; refusing unverified install"
	[ "$(sha256 "$archive_path")" = "$expected" ] || die "SHA-256 mismatch for $ASSET; refusing to install"

	tar -tzf "$archive_path" >"$work/tar.list" 2>/dev/null || die "could not read archive: $ASSET"
	tar -tvzf "$archive_path" >"$work/tar.verbose" 2>/dev/null || die "could not inspect archive: $ASSET"
	awk '
		{
			if ($0 == "hgvs" || $0 == "LICENSE-MIT" || $0 == "LICENSE-APACHE") {
				seen[$0]++
			} else {
				bad = 1
			}
			total++
		}
		END {
			if (bad || total != 3 || seen["hgvs"] != 1 || seen["LICENSE-MIT"] != 1 || seen["LICENSE-APACHE"] != 1) exit 1
		}
	' "$work/tar.list" || die "archive $ASSET contains unexpected or missing files"
	awk '
		{
			if (substr($0, 1, 1) != "-" || index($0, " -> ") > 0 || index($0, " link to ") > 0) bad = 1
			total++
		}
		END {
			if (bad || total != 3) exit 1
		}
	' "$work/tar.verbose" || die "archive $ASSET contains non-regular file entries"

	mkdir "$work/unpacked"
	tar -xzf "$archive_path" -C "$work/unpacked" || die "could not extract archive: $ASSET"
	for member in hgvs LICENSE-MIT LICENSE-APACHE; do
		[ -f "$work/unpacked/$member" ] && [ ! -L "$work/unpacked/$member" ] || die "extracted $member is not a regular file"
	done

	[ -n "$INSTALL_DIR" ] || die 'install directory is empty; set HOME or pass --dir'
	while :; do
		case $INSTALL_DIR in
		/) break ;;
		*/) INSTALL_DIR=${INSTALL_DIR%/} ;;
		*) break ;;
		esac
	done
	REQUESTED_INSTALL_DIR=$INSTALL_DIR
	[ ! -L "$INSTALL_DIR" ] || die "refusing symbolic-link install directory: $INSTALL_DIR"
	if [ -e "$INSTALL_DIR" ]; then
		[ -d "$INSTALL_DIR" ] || die "install destination is not a directory: $INSTALL_DIR"
	else
		mkdir -p "$INSTALL_DIR"
	fi
	[ -d "$INSTALL_DIR" ] && [ ! -L "$INSTALL_DIR" ] || die "install directory is not a real directory: $INSTALL_DIR"
	INSTALL_DIR=$(cd "$INSTALL_DIR" && pwd -P)
	installed=$INSTALL_DIR/hgvs
	[ ! -L "$installed" ] || die "refusing symbolic-link target: $installed"
	[ ! -e "$installed" ] || [ -f "$installed" ] || die "refusing non-file target: $installed"

	stage=$(mktemp "$INSTALL_DIR/.hgvs.stage.XXXXXX")
	cp -- "$work/unpacked/hgvs" "$stage"
	chmod 755 "$stage"
	reported=$("$stage" --version 2>/dev/null) || die 'the downloaded hgvs does not run on this system; Linux needs glibc 2.28 or newer and macOS needs 11 or newer'
	[ "$reported" = "hgvs $VERSION" ] || die "expected 'hgvs $VERSION', staged binary reported '$reported'"

	[ ! -L "$installed" ] || die "refusing symbolic-link target: $installed"
	mv -f -- "$stage" "$installed"
	stage=

	printf 'Installed %s to %s\n' "$reported" "$installed"
	case ":${PATH:-}:" in
	*":$INSTALL_DIR:"* | *":$REQUESTED_INSTALL_DIR:"*) ;;
	*)
		quoted=$(printf "'%s'" "$(printf '%s' "$INSTALL_DIR" | sed "s/'/'\\\\''/g")")
		printf 'Add %s to your PATH:\n  export PATH=%s:"$PATH"\n' "$INSTALL_DIR" "$quoted"
		;;
	esac
}

main "$@"
