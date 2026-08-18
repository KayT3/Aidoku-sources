#!/bin/sh
# Packages sources into .aix files and collects them into a source list.
# Runs inside the image build, see the Dockerfile.
set -eu

SOURCES="${SOURCES:-}"
LIST_NAME="${LIST_NAME:-Aidoku Local Sources}"

if [ -n "$SOURCES" ]; then
	set -- $(for id in $SOURCES; do echo "sources/$id"; done)
else
	set -- sources/*/
fi

failed=""
for dir in "$@"; do
	id=$(basename "$dir")
	echo "==> packaging $id"
	# `aidoku package` copies the FIRST wasm it finds in the build directory,
	# and every source shares one here, so clear them out first. Without this
	# each source gets packaged around another source's binary. Cargo re-links
	# the one it needs even when the build is otherwise up to date.
	rm -f "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release"/*.wasm
	# a single broken source shouldn't cost you the whole image
	if ! (cd "$dir" && aidoku package); then
		failed="$failed $id"
	fi
done

set -- $(ls sources/*/package.aix 2>/dev/null || true)
if [ "$#" -eq 0 ]; then
	echo "!! no sources were packaged" >&2
	exit 1
fi

echo "==> building source list from $# package(s)"
aidoku build "$@" --output /out --name "$LIST_NAME"

# the landing page from the repo, so the local server looks like the real one
cp public/index.html public/main.js public/styles.css /out/

# that page hardcodes the public repo url, so point it at whichever host it is
# actually being served from
sed -i 's|window.location = "aidoku://addSourceList?url=https://aidoku-community.github.io/sources/index.min.json"|window.location = "aidoku://addSourceList?url=" + location.origin + "/index.min.json"|' /out/index.html
sed -i 's|https://aidoku-community.github.io/sources/index.min.json|<span id="list-url"></span>|' /out/index.html
sed -i 's|</body>|<script>document.getElementById("list-url").textContent = location.origin + "/index.min.json";</script></body>|' /out/index.html

# keep the build layer small, the compiled artifacts are not needed past here
rm -rf "$CARGO_TARGET_DIR"

if [ -n "$failed" ]; then
	echo "!! failed to package:$failed"
fi
