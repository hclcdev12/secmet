#!/usr/bin/env bash
# Construit l'AppImage de « SecMet Clé USB » (crates/secmet-key-writer) :
# un seul binaire Rust (egui), avec pour seul repli libxkbcommon-x11 (X11). Comme l'AppImage
# de SecMet, l'assemblage se fait dans le conteneur Ubuntu 24.04 pour que
# la glibc exigée reste celle de Mint 22 / Ubuntu 24.04 (2.39).
# SECMET_APPIMAGE_NATIVE=1 force un assemblage sur la machine courante.
#
# Sortie : dist/secmet-key-writer_<version>_x86_64.AppImage
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PKG_DIR="$ROOT_DIR/packaging"
STAGE_DIR="$PKG_DIR/key_writer_stage"
DIST_DIR="$ROOT_DIR/dist"
TOOLS_DIR="$PKG_DIR/tools"

if [[ -z "${SECMET_IN_CONTAINER:-}" && "${SECMET_APPIMAGE_NATIVE:-0}" != "1" ]]; then
    engine=""
    if command -v podman >/dev/null 2>&1; then
        engine=podman
    elif command -v docker >/dev/null 2>&1; then
        engine=docker
    fi
    if [[ -z "$engine" ]]; then
        echo "ERREUR: podman ou docker requis pour assembler l'AppImage dans Ubuntu 24.04." >&2
        echo "        (SECMET_APPIMAGE_NATIVE=1 pour assembler ici, au risque d'une glibc trop récente)" >&2
        exit 1
    fi
    IMAGE="secmet-appimage-builder:ubuntu24.04"
    echo "Image de construction ($engine) : $IMAGE"
    # SECMET_APT_MIRROR : miroir Ubuntu de l'image de construction (CI).
    mirror=()
    [[ -n "${SECMET_APT_MIRROR:-}" ]] && mirror=(--build-arg "APT_MIRROR=$SECMET_APT_MIRROR")
    "$engine" build "${mirror[@]}" -t "$IMAGE" -f "$PKG_DIR/appimage.Containerfile" "$PKG_DIR"
    mkdir -p "$ROOT_DIR/target-appimage" "$DIST_DIR"
    exec "$engine" run --rm \
        -v "$ROOT_DIR:/src:Z" \
        -v secmet-appimage-cargo-registry:/usr/local/cargo/registry:Z \
        -e CARGO_TARGET_DIR=/src/target-appimage \
        -w /src \
        "$IMAGE" ./packaging/build_key_writer_appimage.sh
fi

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT_DIR/target}"
BINARY="$TARGET_DIR/release/secmet-key-writer"
VERSION="$(grep -m1 '^version' "$ROOT_DIR/crates/secmet-key-writer/Cargo.toml" | sed -E 's/version = "([^"]+)"/\1/')"
ARCH="$(uname -m)"
OUT="$DIST_DIR/secmet-key-writer_${VERSION}_${ARCH}.AppImage"

echo "== secmet-key-writer $VERSION : compilation"
( cd "$ROOT_DIR" && cargo build --release -p secmet-key-writer )
[[ -x "$BINARY" ]] || { echo "ERREUR: $BINARY introuvable" >&2; exit 1; }

LINUXDEPLOY="$TOOLS_DIR/linuxdeploy-${ARCH}.AppImage"
if [[ ! -x "$LINUXDEPLOY" ]]; then
    echo "== téléchargement de linuxdeploy"
    mkdir -p "$TOOLS_DIR"
    curl -fL --retry 3 -o "$LINUXDEPLOY" \
        "https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-${ARCH}.AppImage"
    chmod +x "$LINUXDEPLOY"
fi

echo "== arborescence"
rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR/usr/bin" "$STAGE_DIR/usr/share/applications" \
    "$STAGE_DIR/usr/share/icons/hicolor/scalable/apps" "$STAGE_DIR/usr/share/doc/secmet-key-writer"
install -m 0755 "$BINARY" "$STAGE_DIR/usr/bin/secmet-key-writer"
install -m 0644 "$PKG_DIR/secmet-key-writer.desktop" "$STAGE_DIR/usr/share/applications/"
install -m 0644 "$ROOT_DIR/content/SecMet_icon.svg" \
    "$STAGE_DIR/usr/share/icons/hicolor/scalable/apps/secmet-key-writer.svg"
install -m 0644 "$ROOT_DIR/LICENSE" "$STAGE_DIR/usr/share/doc/secmet-key-writer/LICENSE"
# Avis de licences tierces (crates, polices egui, runtime AppImage), lu par
# la fenêtre « À propos » et par --licenses : généré par make licenses.
cat "$PKG_DIR/licenses/key-writer-linux.txt" "$PKG_DIR/licenses/appimage-runtime.txt" \
    > "$STAGE_DIR/usr/share/doc/secmet-key-writer/THIRD_PARTY_LICENSES.txt"
chmod 0644 "$STAGE_DIR/usr/share/doc/secmet-key-writer/THIRD_PARTY_LICENSES.txt"
# Repli X11 : winit charge libxkbcommon-x11 de l'hôte, absente d'une Debian
# XFCE minimale (« Library libxkbcommon-x11.so could not be loaded »,
# campagne de la 0.6.8-rc1). Le trio libxkbcommon, libxkbcommon-x11,
# libxcb-xkb est embarqué à part, et AppRun ne s'en sert que si l'hôte n'a
# pas libxkbcommon-x11 : les bibliothèques de l'hôte restent prioritaires.
# Hors de usr/lib : linuxdeploy y aurait recopié leurs dépendances et pointé
# le binaire dessus (RUNPATH), remplaçant toujours celles de l'hôte.
FALLBACK="$STAGE_DIR/usr/share/secmet-key-writer/x11-fallback"
mkdir -p "$FALLBACK"
for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
    src="$(/sbin/ldconfig -p | awk -v l="$lib" '$1 == l && /x86-64/ { print $NF; exit }')"
    [[ -n "$src" ]] || { echo "ERREUR: $lib introuvable (paquets libxkbcommon-x11-0, libxcb-xkb1)" >&2; exit 1; }
    install -m 0644 "$(readlink -f "$src")" "$FALLBACK/$lib"
done
for pkg in libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1; do
    if [[ -r "/usr/share/doc/$pkg/copyright" ]]; then
        printf '\n==== %s (repli X11 embarqué) ====\n\n' "$pkg"
        cat "/usr/share/doc/$pkg/copyright"
    fi
done >> "$STAGE_DIR/usr/share/doc/secmet-key-writer/THIRD_PARTY_LICENSES.txt"
# AppRun : l'exécutable lui-même. linuxdeploy n'embarque aucune
# bibliothèque : le binaire ne lie que la glibc et charge Wayland/X11/EGL de
# l'hôte à l'exécution, sauf le repli X11 ci-dessus.
cat > "$STAGE_DIR/AppRun" <<'APPRUN'
#! /bin/bash
APPDIR="${APPDIR:-"$(dirname "$(readlink -f "$0")")"}"
ldconfig_bin="$(command -v ldconfig || echo /sbin/ldconfig)"
if ! "$ldconfig_bin" -p 2>/dev/null | grep -q 'libxkbcommon-x11\.so\.0 .*x86-64'; then
    export LD_LIBRARY_PATH="$APPDIR/usr/share/secmet-key-writer/x11-fallback${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
exec "$APPDIR/usr/bin/secmet-key-writer" "$@"
APPRUN
chmod 0755 "$STAGE_DIR/AppRun"

echo "== assemblage"
mkdir -p "$DIST_DIR"
export APPIMAGE_EXTRACT_AND_RUN=1
TMP_OUT_DIR="$(mktemp -d "${TMPDIR:-/tmp}/secmet-key-writer.XXXXXX")"
(
    cd "$TMP_OUT_DIR" && "$LINUXDEPLOY" --appimage-extract-and-run \
        --appdir "$STAGE_DIR" \
        -e "$STAGE_DIR/usr/bin/secmet-key-writer" \
        -d "$STAGE_DIR/usr/share/applications/secmet-key-writer.desktop" \
        -i "$STAGE_DIR/usr/share/icons/hicolor/scalable/apps/secmet-key-writer.svg" \
        --output appimage
)
OUT_FILE="$(find "$TMP_OUT_DIR" -maxdepth 1 -name '*.AppImage' | head -1)"
[[ -n "$OUT_FILE" ]] || { echo "ERREUR: aucune AppImage produite" >&2; rm -rf "$TMP_OUT_DIR"; exit 1; }
mv -f "$OUT_FILE" "$OUT"
rm -rf "$TMP_OUT_DIR" "$STAGE_DIR"
echo "AppImage : $OUT ($(du -h "$OUT" | cut -f1))"
