#!/usr/bin/env bash
# Builds the PostgreSQL that the Linux installer carries (brief ALG-10 rule B3) from the official source, checked
# against the SHA-256 pinned in postgresql.env, with only what the app needs: the server, initdb and pg_ctl with their
# files, and no library beyond the C library (no ICU, OpenSSL, readline or zlib). The programs find their own libpq
# through $ORIGIN, so the folder works wherever it is put: in the installer, and for "devtool db-up" in the checks.
#
# Usage: scripts/postgresql/build-linux.sh DEST
#        scripts/postgresql/build-linux.sh DEST --source DIR   (development only: an unpacked source of the same
#                                                              version; the pipelines always use the checked tarball)
# Needs: curl, bzip2, gcc, make and patchelf.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=SCRIPTDIR/postgresql.env
. "$here/postgresql.env"

dest="${1:?usage: build-linux.sh DEST [--source DIR]}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if [ "${2:-}" = "--source" ]; then
  src="$(cd "${3:?--source needs a folder}" && pwd)"
else
  tarball="$work/postgresql-$PG_VERSION.tar.bz2"
  curl --fail --location --retry 3 --silent --show-error --output "$tarball" \
    "https://ftp.postgresql.org/pub/source/v$PG_VERSION/postgresql-$PG_VERSION.tar.bz2"
  echo "$PG_SOURCE_SHA256  $tarball" | sha256sum --check --strict -
  tar -xjf "$tarball" -C "$work"
  src="$work/postgresql-$PG_VERSION"
fi
# The licence text in the notices is the repository's copy; it must be this version's own.
cmp "$src/COPYRIGHT" "$here/COPYRIGHT"

# A prefix whose name holds "postgres" keeps lib/ and share/ without an extra postgresql/ level.
prefix="$work/install/postgresql"
build="$work/build"
mkdir -p "$build"
(cd "$build" && "$src/configure" --quiet --prefix="$prefix" --disable-rpath \
  --without-icu --without-readline --without-zlib)
make -C "$build" -j"$(nproc)" -s
make -C "$build" -s install

rm -rf "$dest"
mkdir -p "$dest/bin" "$dest/lib"
for program in postgres initdb pg_ctl; do
  cp "$prefix/bin/$program" "$dest/bin/"
done
# libpq for initdb and pg_ctl, and the server's own modules (PL/pgSQL, text search, encodings); no client libraries.
cp -L "$prefix/lib/libpq.so.5" "$dest/lib/"
find "$prefix/lib" -maxdepth 1 -name '*.so' ! -name 'libpq.so' ! -name 'libecpg*' ! -name 'libpgtypes*' \
  -exec cp -L {} "$dest/lib/" \;
cp -R "$prefix/share" "$dest/share"
cp "$here/COPYRIGHT" "$dest/COPYRIGHT"

# $ORIGIN is the loader's own word for the program's folder, so it stays literal.
# shellcheck disable=SC2016
for file in "$dest"/bin/*; do
  patchelf --set-rpath '$ORIGIN/../lib' "$file"
done
# shellcheck disable=SC2016
for file in "$dest"/lib/*; do
  patchelf --set-rpath '$ORIGIN' "$file"
done

# The folder must run from where it is, needing nothing but the C library.
"$dest/bin/pg_ctl" --version
"$dest/bin/postgres" --version
for file in "$dest"/bin/*; do
  echo "$(basename "$file") needs: $(ldd "$file" | awk '{print $1}' | tr '\n' ' ')"
done
du -sh "$dest"
