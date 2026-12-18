#!/usr/bin/env bash
# Test de l'agrandissement de la partition d'export par `secmet-first-boot`
# (overlay), hors de la clé : partitions, montages et tailles factices,
# commandes système remplacées par des doublures dans le PATH (findmnt,
# lsblk, blockdev, sfdisk, mount, umount, partprobe, mkfs.exfat, logger).
# Vérifie qu'un export non vide, ou illisible, n'est jamais reformaté, que
# l'export déjà monté par fstab est lu sur place sans second montage
# (recette 0.6.6, réserve 7), et qu'un export vide est bien agrandi.
#
# usage : packaging/live/tests/first-boot.sh        (code 0 si tout passe)
set -euo pipefail
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
SCRIPT="$ROOT_DIR/packaging/live/overlay/usr/local/bin/secmet-first-boot"
T="$(mktemp -d "${TMPDIR:-/tmp}/secmet-first-boot-XXXXXX")"
trap 'rm -rf "$T"' EXIT
BIN="$T/bin"
mkdir -p "$BIN"
failures=0

# Le script exige un vrai périphérique bloc pour l'export (`[ -b ]`). Les
# doublures interceptent toute commande qui y toucherait : on prend le
# premier périphérique bloc présent, seulement pour ce test d'existence.
EXP=""
for dev in /dev/loop0 /dev/loop1 /dev/zram0 /dev/sda /dev/vda /dev/nvme0n1; do
    if [ -b "$dev" ]; then EXP="$dev"; break; fi
done
if [ -z "$EXP" ]; then
    echo "first-boot : ignoré (aucun périphérique bloc pour le test d'existence)"
    exit 0
fi

export SECMET_LIB="$ROOT_DIR/packaging/live/overlay/usr/local/lib/secmet"
export SECMET_ROOT_UID
SECMET_ROOT_UID=$(id -u)

# --- doublures -------------------------------------------------------------
# $FAKE_EXP : nom de l'export ; $FAKE_EXP_MOUNT : son montage (vide : non
# monté) ; $FAKE_EXP_CONTENT : contenu vu par un montage en lecture seule
# (« echec » : montage refusé) ; $FAKE_GAP : secteurs libres après l'export.
cat > "$BIN/findmnt" <<'SH'
#!/bin/sh
case "$*" in
    *--mountpoint*) echo /dev/fakekey2 ;;
    *--source*) [ -n "${FAKE_EXP_MOUNT:-}" ] && echo "$FAKE_EXP_MOUNT" ;;
esac
exit 0
SH
cat > "$BIN/lsblk" <<'SH'
#!/bin/sh
case "$*" in
    *PKNAME*) echo fakekey ;;
    *NAME,LABEL*) printf '/dev/fakekey1 SECMET-SYS\n/dev/fakekey2 SECMET-DATA\n%s SECMET-EXP\n' "$FAKE_EXP" ;;
    *PARTN*) echo 3 ;;
    *SIZE*) echo 14G ;;
esac
SH
cat > "$BIN/blockdev" <<'SH'
#!/bin/sh
echo $((4000000 + FAKE_GAP))
SH
cat > "$BIN/sfdisk" <<'SH'
#!/bin/sh
case "$*" in
    *Device,End*) printf 'Device End\n%s 4000000\n' "$FAKE_EXP" ;;
    *Device,Start*) printf 'Device Start\n%s 2048000\n' "$FAKE_EXP" ;;
    # Seul -N lit sa consigne sur l'entrée standard (--relocate non : lire
    # ici bloquait le test lancé depuis un terminal).
    *-N*) cat > /dev/null; echo "sfdisk $*" >> "$FAKE_CALLS" ;;
    *) echo "sfdisk $*" >> "$FAKE_CALLS" ;;
esac
SH
cat > "$BIN/mount" <<'SH'
#!/bin/sh
echo "mount $*" >> "$FAKE_CALLS"
for mp; do :; done
case "$*" in
    *"-o ro"*)
        [ "$FAKE_EXP_CONTENT" = echec ] && exit 32
        [ -n "$FAKE_EXP_CONTENT" ] && touch "$mp/$FAKE_EXP_CONTENT"
        ;;
esac
exit 0
SH
cat > "$BIN/umount" <<'SH'
#!/bin/sh
echo "umount $*" >> "$FAKE_CALLS"
# Un montage en lecture seule factice se vide comme un vrai démontage.
case "$1" in /dev/*) ;; *) find "$1" -mindepth 1 -delete 2>/dev/null ;; esac
exit 0
SH
for cmd in partprobe mkfs.exfat; do
    printf '#!/bin/sh\necho "%s $*" >> "$FAKE_CALLS"\n' "$cmd" > "$BIN/$cmd"
done
printf '#!/bin/sh\n' > "$BIN/sleep"
# blkid -p : type lu sur l'export ($FAKE_BLKID, vide : aucun).
printf '#!/bin/sh\nprintf "%%s" "${FAKE_BLKID:-}"\n' > "$BIN/blkid"
cat > "$BIN/logger" <<'SH'
#!/bin/sh
shift 2
echo "$*" >> "$FAKE_LOGGER"
SH
chmod +x "$BIN"/*

# Données : clé de signature déjà présente, rien à créer.
DATA="$T/data"
mkdir -p "$DATA/config"
: > "$DATA/config/attestation-key.hex"
printf '#!/bin/sh\nexit 0\n' > "$BIN/mountpoint"
chmod +x "$BIN/mountpoint"

# --- cas -------------------------------------------------------------------
# run <nom> <montage de l'export : fstab|aucun> <contenu> <secteurs libres>
run() {
    local name="$1" mounted="$2" content="$3" gap="$4"
    C="$T/$name"; mkdir -p "$C/export"
    : > "$C/calls"; : > "$C/log"
    local mp=""
    if [ "$mounted" = fstab ]; then
        mp="$C/export"
        [ -n "$content" ] && touch "$C/export/$content"
    fi
    SECMET_FIRST_BOOT_DATA="$DATA" FAKE_EXP="$EXP" FAKE_EXP_MOUNT="$mp" \
        FAKE_EXP_CONTENT="$([ "$mounted" = aucun ] && echo "$content")" FAKE_GAP="$gap" \
        FAKE_CALLS="$C/calls" FAKE_LOGGER="$C/log" PATH="$BIN:$PATH" sh "$SCRIPT"
}
check() { # <description> <commande…>
    local what="$1"; shift
    if "$@"; then echo "ok   $what"; else echo "ÉCHEC $what"; failures=$((failures + 1)); fi
}
formatted() { grep -q '^mkfs.exfat' "$C/calls"; }
ro_mount() { grep -q -- '-o ro' "$C/calls"; }
logged() { grep -q "$1" "$C/log"; }

run monte-vide fstab "" 3000000
check "export monté par fstab et vide : agrandi" formatted
check "export monté par fstab : aucun second montage en lecture seule" eval '! ro_mount'

run monte-plein fstab "rapport.pdf" 3000000
check "export monté par fstab avec un fichier : jamais reformaté" eval '! formatted'
check "export monté non vide : journalisé" logged "export non vide"

run demonte-plein aucun "rapport.pdf" 3000000
check "export non monté avec un fichier : lu en lecture seule" ro_mount
check "export non monté avec un fichier : jamais reformaté" eval '! formatted'

run demonte-illisible aucun echec 3000000
check "export illisible : jamais reformaté" eval '! formatted'
check "export illisible : journalisé" logged "export illisible"

run demonte-vide aucun "" 3000000
check "export non monté et vide : agrandi" formatted

run sans-marge fstab "" 1000
check "moins de 64 Mio libres : rien" eval '! formatted && [ ! -s "$C/calls" ]'

run windows-seulement fstab "System Volume Information" 3000000
check "export avec le seul dossier de Windows : agrandi" formatted

# Agrandissement interrompu (L7) : marqueur posé avant sfdisk, retiré après
# mkfs.exfat ; s'il reste, reprise au démarrage suivant, même sans marge et
# sur un export illisible, mais jamais sur un export qui a reçu un fichier.
printf '#!/bin/sh\necho "mkfs.exfat $*" >> "$FAKE_CALLS"\nexit 1\n' > "$BIN/mkfs.exfat"
run interrompu fstab "" 3000000
check "mkfs en échec : marqueur laissé" test -f "$DATA/state/export-growing"
printf '#!/bin/sh\necho "mkfs.exfat $*" >> "$FAKE_CALLS"\n' > "$BIN/mkfs.exfat"
run reprise-sans-marge fstab "" 1000
check "reprise sans marge : reformaté" formatted
check "reprise : journalisée" logged "interrompu au démarrage précédent"
check "reprise faite : marqueur retiré" test ! -e "$DATA/state/export-growing"
mkdir -p "$DATA/state"; : > "$DATA/state/export-growing"
run reprise-illisible aucun echec 1000
check "reprise sur un export illisible sans exFAT : reformaté" formatted
mkdir -p "$DATA/state"; : > "$DATA/state/export-growing"
FAKE_BLKID=exfat run reprise-exfat-abime aucun echec 1000
check "reprise sur un exFAT illisible : jamais reformaté" eval '! formatted'
check "exFAT illisible : marqueur retiré" test ! -e "$DATA/state/export-growing"
cp "$BIN/sfdisk" "$BIN/sfdisk.ok"
cat > "$BIN/sfdisk" <<'SH'
#!/bin/sh
case "$*" in
    *Device,End*) printf 'Device End\n%s 4000000\n' "$FAKE_EXP" ;;
    *Device,Start*) printf 'Device Start\n%s 2048000\n' "$FAKE_EXP" ;;
    *-N*) cat > /dev/null; exit 1 ;;
esac
SH
run sfdisk-echec fstab "" 3000000
check "sfdisk en échec : rien de formaté" eval '! formatted'
check "sfdisk en échec : marqueur retiré" test ! -e "$DATA/state/export-growing"
cp "$BIN/sfdisk.ok" "$BIN/sfdisk"
mkdir -p "$DATA/state"; : > "$DATA/state/export-growing"
run reprise-plein fstab "rapport.pdf" 1000
check "reprise sur un export qui a reçu un fichier : jamais reformaté" eval '! formatted'
check "marqueur retiré (plus de reprise)" test ! -e "$DATA/state/export-growing"
run sans-marqueur fstab "" 1000
check "sans marqueur ni marge : rien" eval '! formatted'

# Clé de signature absente : créée par `secmet-release keygen`, lancé par
# setpriv sous l'uid de l'opérateur, jamais par root (audit de sécurité du
# 2026-12-07, H1). Doublures : setpriv note ses options puis exécute la
# commande ; secmet-release écrit la clé et note son appel.
cat > "$BIN/setpriv" <<'SH'
#!/bin/sh
args=
while [ $# -gt 0 ] && [ "$1" != -- ]; do args="$args $1"; shift; done
shift
echo "setpriv$args" >> "$FAKE_CALLS"
exec "$@"
SH
cat > "$BIN/secmet-release" <<'SH'
#!/bin/sh
echo "secmet-release $*" >> "$FAKE_CALLS"
: > "$2"
printf 'public_key   : ab\nkey_id       : cd\n'
SH
chmod +x "$BIN/setpriv" "$BIN/secmet-release"
rm -f "$DATA/config/attestation-key.hex"
run cle-absente fstab "rapport.pdf" 1000
check "clé absente : créée" test -f "$DATA/config/attestation-key.hex"
check "clé créée sous l'uid 1000 (setpriv)" grep -qx "setpriv --reuid=1000 --regid=1000 --clear-groups" "$C/calls"
check "setpriv avant keygen" eval '[ "$(grep -n "" "$C/calls" | grep -m1 setpriv | cut -d: -f1)" -lt "$(grep -n "" "$C/calls" | grep -m1 "secmet-release keygen" | cut -d: -f1)" ]'
check "clé créée : journalisée" logged "clé de signature des certificats créée"

# config remplacé hors de la clé par un lien vers un dossier du système :
# rien n'est changé derrière le lien, aucune clé n'y est créée (audit de
# sécurité du 2026-12-15, point 6).
rm -rf "$DATA/config"
mkdir -m 755 "$T/victime"
ln -s "$T/victime" "$DATA/config"
run config-lien fstab "rapport.pdf" 1000
check "config en lien : droits de la cible inchangés" eval '[ "$(stat -c %a "$T/victime")" = 755 ]'
check "config en lien : aucune clé créée derrière le lien" eval '[ -z "$(ls -A "$T/victime")" ]'
check "config en lien : keygen jamais lancé" eval '! grep -q "secmet-release keygen" "$C/calls"'
check "config en lien : journalisé" logged "config n'est pas un vrai dossier"
rm -f "$DATA/config"

if [ "$failures" -ne 0 ]; then
    echo "first-boot : $failures échec(s)"
    exit 1
fi
echo "first-boot : tous les cas passent"
