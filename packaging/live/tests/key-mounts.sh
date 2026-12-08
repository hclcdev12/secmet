#!/usr/bin/env bash
# Test du script de démarrage de la clé `secmet-key-mounts` (overlay), hors
# de la clé : disques, étiquettes et montages factices, commandes système
# remplacées par des doublures dans le PATH (findmnt, lsblk, blkid, mount,
# umount, logger). Vérifie que données et export viennent toujours de la
# clé démarrée quand une autre clé SecMet est branchée, et le cas de la
# copie en mémoire (disque démarré inconnu : étiquette unique exigée).
#
# usage : packaging/live/tests/key-mounts.sh        (code 0 si tout passe)
set -euo pipefail
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
SCRIPT="$ROOT_DIR/packaging/live/overlay/usr/local/sbin/secmet-key-mounts"
T="$(mktemp -d "${TMPDIR:-/tmp}/secmet-key-mounts-XXXXXX")"
trap 'rm -rf "$T"' EXIT
BIN="$T/bin"
mkdir -p "$BIN"
failures=0

# --- doublures -------------------------------------------------------------
# $FAKE_PARTS : « disque partition étiquette » par ligne ;
# $FAKE_MOUNTS : « point_de_montage périphérique » par ligne ;
# $FAKE_MEDIUM : source de /run/live/medium (vide : copie en mémoire).
cat > "$BIN/findmnt" <<'SH'
#!/bin/sh
case "$*" in
    *--fstab*FSTYPE*/media/secmet-data*) echo ext4 ;;
    *--fstab*FSTYPE*/media/secmet-export*) echo exfat ;;
    *--fstab*OPTIONS*) echo "defaults,nofail" ;;
    *"/run/live/medium"*) [ -n "${FAKE_MEDIUM:-}" ] && echo "$FAKE_MEDIUM" || exit 1 ;;
    *--mountpoint*)
        for mp; do :; done
        awk -v m="$mp" '$1 == m { print $2 }' "$FAKE_MOUNTS" ;;
esac
SH
cat > "$BIN/lsblk" <<'SH'
#!/bin/sh
for dev; do :; done
case "$*" in
    *PKNAME*) awk -v p="${dev#/dev/}" '$2 == p { print $1 }' "$FAKE_PARTS" ;;
    *NAME,LABEL*) awk -v d="${dev#/dev/}" '$1 == d { print "/dev/" $2 " " $3 }' "$FAKE_PARTS" ;;
esac
SH
cat > "$BIN/blkid" <<'SH'
#!/bin/sh
# blkid -t LABEL=<étiquette> -o device
label=${2#LABEL=}
awk -v l="$label" '$3 == l { print "/dev/" $2 }' "$FAKE_PARTS"
SH
cat > "$BIN/mount" <<'SH'
#!/bin/sh
# mount [-t type] [-o options] <périphérique> <dossier>
echo "mount $*" >> "$FAKE_CALLS"
n=$#; dev=$(eval echo "\${$((n - 1))}"); mp=$(eval echo "\${$n}")
echo "$mp $dev" >> "$FAKE_MOUNTS"
SH
cat > "$BIN/umount" <<'SH'
#!/bin/sh
# FAKE_UMOUNT=occupe : seul « umount -l » réussit ; =echec : tout échoue.
echo "umount $*" >> "$FAKE_CALLS"
case "${FAKE_UMOUNT:-}" in
    echec) exit 32 ;;
    occupe) [ "$1" = -l ] || exit 32 ;;
esac
[ "$1" = -l ] && shift
awk -v m="$1" '$1 != m' "$FAKE_MOUNTS" > "$FAKE_MOUNTS.new"; mv "$FAKE_MOUNTS.new" "$FAKE_MOUNTS"
SH
cat > "$BIN/logger" <<'SH'
#!/bin/sh
shift 2
echo "$*" >> "$FAKE_LOGGER"
SH
chmod +x "$BIN"/*

# --- cas -------------------------------------------------------------------
# run <nom> <médium> <parts> <montages> : lance le script, rend l'état.
run() {
    local name="$1"
    C="$T/$name"; mkdir -p "$C"
    printf '%b' "$3" > "$C/parts"
    printf '%b' "$4" > "$C/mounts"
    : > "$C/calls"; : > "$C/log"
    RC=0
    FAKE_MEDIUM="$2" FAKE_PARTS="$C/parts" FAKE_MOUNTS="$C/mounts" \
        FAKE_CALLS="$C/calls" FAKE_LOGGER="$C/log" PATH="$BIN:$PATH" sh "$SCRIPT" || RC=$?
}
check() { # <description> <commande…>
    local what="$1"; shift
    if "$@"; then echo "ok    $what"; else echo "ÉCHEC $what"; failures=$((failures + 1)); fi
}
mounted() { grep -qx "$1 $2" "$C/mounts"; }

TWO_KEYS="sdb sdb1 SECMET-SYS\nsdb sdb2 SECMET-DATA\nsdb sdb3 SECMET-EXP\nsdc sdc1 SECMET-SYS\nsdc sdc2 SECMET-DATA\nsdc sdc3 SECMET-EXP\n"

# 1. Une seule clé, bien montée : rien ne change.
run seule /dev/sdb1 "sdb sdb1 SECMET-SYS\nsdb sdb2 SECMET-DATA\nsdb sdb3 SECMET-EXP\n" \
    "/media/secmet-data /dev/sdb2\n/media/secmet-export /dev/sdb3\n"
check "clé seule : aucun montage changé" test ! -s "$C/calls"

# 2. Deux clés, fstab a pris celles de l'autre : démontées, remplacées.
run autre-cle /dev/sdb1 "$TWO_KEYS" \
    "/media/secmet-data /dev/sdc2\n/media/secmet-export /dev/sdc3\n"
check "deux clés : données de la clé démarrée" mounted /media/secmet-data /dev/sdb2
check "deux clés : export de la clé démarrée" mounted /media/secmet-export /dev/sdb3
check "deux clés : rien de l'autre clé" bash -c "! grep -q sdc '$C/mounts'"
check "deux clés : options de fstab" grep -q -- "-t ext4 -o defaults,nofail /dev/sdb2 /media/secmet-data" "$C/calls"
check "deux clés : journal" grep -q "n'est pas sur la clé démarrée" "$C/log"

# 3. Données justes, export de l'autre clé, et export non monté du tout.
run export-croise /dev/sdb1 "$TWO_KEYS" \
    "/media/secmet-data /dev/sdb2\n/media/secmet-export /dev/sdc3\n"
check "export croisé : remplacé" mounted /media/secmet-export /dev/sdb3
check "export croisé : données intactes" bash -c "! grep -q 'secmet-data' '$C/calls'"
run export-absent /dev/sdb1 "$TWO_KEYS" "/media/secmet-data /dev/sdb2\n"
check "export non monté : monté depuis la clé démarrée" mounted /media/secmet-export /dev/sdb3

# 4. Clé démarrée sans partition d'export : l'autre n'est pas prise.
run sans-export /dev/sdb1 "sdb sdb1 SECMET-SYS\nsdb sdb2 SECMET-DATA\nsdc sdc3 SECMET-EXP\n" \
    "/media/secmet-data /dev/sdb2\n/media/secmet-export /dev/sdc3\n"
check "sans export : celui de l'autre clé démonté" bash -c "! grep -q secmet-export '$C/mounts'"
check "sans export : journal" grep -q "pas de partition SECMET-EXP" "$C/log"

# 5. Copie en mémoire (médium inconnu) : une seule clé, gardée ; deux, rien.
run toram-seule "" "sdb sdb2 SECMET-DATA\nsdb sdb3 SECMET-EXP\n" \
    "/media/secmet-data /dev/sdb2\n/media/secmet-export /dev/sdb3\n"
check "copie en mémoire, une clé : gardée" test ! -s "$C/calls"
run toram-deux "" "$TWO_KEYS" "/media/secmet-data /dev/sdc2\n/media/secmet-export /dev/sdb3\n"
check "copie en mémoire, deux clés : rien de monté" test ! -s "$C/mounts"
check "copie en mémoire, deux clés : journal" grep -q "plusieurs supports" "$C/log"

# 6. Montage de l'autre clé occupé : démonté paresseusement, remplacé (L8).
FAKE_UMOUNT=occupe run occupe /dev/sdb1 "$TWO_KEYS" \
    "/media/secmet-data /dev/sdc2\n/media/secmet-export /dev/sdc3\n"
check "occupé : démontage paresseux" grep -q "umount -l /media/secmet-data" "$C/calls"
check "occupé : données de la clé démarrée" mounted /media/secmet-data /dev/sdb2
check "occupé : code 0" test "$RC" = 0

# 7. Démontage impossible : code 1 (les services de la clé ne démarrent
# pas), rien n'est monté par-dessus.
FAKE_UMOUNT=echec run indemontable /dev/sdb1 "$TWO_KEYS" \
    "/media/secmet-data /dev/sdc2\n/media/secmet-export /dev/sdb3\n"
check "indémontable : code 1" test "$RC" = 1
check "indémontable : rien monté par-dessus" bash -c "! grep -q '^mount' '$C/calls'"
check "indémontable : journal" grep -q "services de la clé non démarrés" "$C/log"

echo
if [[ $failures -gt 0 ]]; then
    echo "secmet-key-mounts : $failures échec(s)"
    exit 1
fi
echo "secmet-key-mounts : tous les cas passent"
