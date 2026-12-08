#!/usr/bin/env bash
# Fabrique une clé USB SecMet (Annexe M) à partir de l'image produite par
# build_live.sh : trois partitions GPT (système, données, export), GRUB
# UEFI (chaîne signée Debian, Secure Boot) et BIOS, données initialisées
# avec le schéma de propriétés attendu par SecMet et son helper, clé de
# signature des certificats créée tout de suite (son key_id est affiché :
# à enregistrer chez le client).
#
# usage : sudo packaging/live/secmet-make-key.sh /dev/sdX [--data-size 4G]
#                [--system-only] [--yes]
#        sudo packaging/live/secmet-make-key.sh image.img [--size 16G] …
#   --system-only : réécrit seulement la partition système (mise à jour de
#                   l'image) ; données, lots, clé de signature conservés.
#                   Refusé si un lot ouvert tournerait ensuite sous une autre
#                   version que la sienne (le clôturer d'abord).
#   --yes         : pas de confirmation interactive.
#   image.img     : fichier image (créé à --size, défaut 16G) attaché à un
#                   périphérique boucle : clé virtuelle pour QEMU.
#
# Source : dist/live/ (vmlinuz, initrd.img, filesystem.squashfs, efi/, bios/).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
LIVE_DIR="${SECMET_LIVE_DIR:-$ROOT_DIR/dist/live}"
DEV=""
DATA_SIZE="4G"
IMAGE_SIZE="16G"
SYSTEM_ONLY=0
ASSUME_YES=0
LOOP=""
IMAGE_FILE=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --data-size) DATA_SIZE="$2"; shift ;;
        --system-only) SYSTEM_ONLY=1 ;;
        --yes) ASSUME_YES=1 ;;
        --size) IMAGE_SIZE="$2"; shift ;;
        -h|--help) sed -n '2,19p' "${BASH_SOURCE[0]}"; exit 0 ;;
        -*) echo "argument inconnu : $1" >&2; exit 2 ;;
        *) DEV="$1" ;;
    esac
    shift
done

die() { echo "ERREUR : $*" >&2; exit 1; }
[[ $EUID -eq 0 ]] || die "à lancer en root (sudo)"
[[ -n "$DEV" ]] || die "périphérique bloc (ex. /dev/sdc) ou fichier image attendu"
if [[ ! -b "$DEV" ]]; then
    # Fichier image : clé virtuelle (QEMU, essais), via un périphérique boucle.
    [[ "$SYSTEM_ONLY" -eq 1 && ! -f "$DEV" ]] && die "$DEV absent"
    [[ -f "$DEV" ]] || truncate -s "$IMAGE_SIZE" "$DEV"
    LOOP="$(losetup -fP --show "$DEV")" || die "losetup impossible (conteneur privilégié requis)"
    IMAGE_FILE="$DEV"; DEV="$LOOP"
    ASSUME_YES=1
fi
for f in vmlinuz initrd.img filesystem.squashfs; do
    [[ -f "$LIVE_DIR/$f" ]] || die "$LIVE_DIR/$f absent : lancez make live"
done
for t in sfdisk mkfs.vfat mkfs.ext4 mkfs.exfat partprobe xxd sha256sum; do
    command -v "$t" >/dev/null 2>&1 || die "outil requis : $t"
done
if findmnt -no SOURCE / | grep -q "^$DEV"; then die "$DEV porte le système en cours"; fi
part() { # <n> → chemin de la partition n
    if [[ "$DEV" =~ [0-9]$ ]]; then echo "${DEV}p$1"; else echo "${DEV}$1"; fi
}
# Attributs GPT (Annexe M §M.3, comme make_key_image.sh) : système en
# lecture seule, masqué, sans lettre de lecteur (bits 60, 62, 63) ; données
# masquées, sans lettre (62, 63) ; export sans attribut (visible sous
# Windows). Ignorés par le firmware et par Linux. Jamais le bit 1.
SYS_ATTRS="GUID:60,62,63"
DATA_ATTRS="GUID:62,63"

# >>> open_lot_blocker (testé seul : packaging/live/tests/make-key-lots.sh)
# open_lot_blocker <racine des données> <version de l'image> : affiche le
# premier lot ouvert qui ne tournerait plus sous sa version après la
# réécriture du système (« L-… (secmet X) »), rien sinon. Au démarrage, la
# clé fait tourner la version de l'image, ou une version de app/ plus
# récente qu'elle (secmet-app-update) : un lot ouvert sous X reste sous X
# si X est la version de l'image, ou si app/X existe et que X est plus
# récente que l'image. Lot illisible : version inconnue, bloquant. (Audit
# de logique du 2026-12-08, M10 : le lot reprenait sous la nouvelle
# version.)
open_lot_blocker() {
    local data="$1" image="$2" f st sw newest
    for f in "$data"/lots/*/lot.json; do
        [[ -e "$f" || -L "$f" ]] || continue
        st=""; sw=""
        if [[ -f "$f" && ! -L "$f" ]]; then
            st=$(sed -n 's/^  "status": "\([a-z_]*\)",\{0,1\}$/\1/p' "$f" | head -1)
            sw=$(sed -n 's/^  "software": "secmet \([^" ]*\)",\{0,1\}$/\1/p' "$f" | head -1)
        fi
        case "$st" in closed|abandoned) continue ;; esac
        [[ -n "$sw" && "$sw" == "$image" ]] && continue
        if [[ -n "$sw" && -d "$data/app/$sw" && ! -L "$data/app/$sw" ]]; then
            newest=$(printf '%s\n%s\n' "$sw" "$image" | sort -V | tail -1)
            [[ "$newest" == "$sw" ]] && continue
        fi
        echo "$(basename "$(dirname "$f")") (secmet ${sw:-?})"
        return
    done
}
# <<< open_lot_blocker

if [[ "$SYSTEM_ONLY" -eq 1 ]]; then
    # Nettoyage sur tout chemin de sortie de la vérification (die, umount
    # en échec sous set -e) ; remplacé par le cleanup général plus bas.
    CHECK_MNT=""
    early_cleanup() {
        if [[ -n "$CHECK_MNT" ]]; then
            umount "$CHECK_MNT" 2>/dev/null || true
            rmdir "$CHECK_MNT" 2>/dev/null || true
        fi
        [[ -n "$LOOP" ]] && losetup -d "$LOOP" 2>/dev/null || true
    }
    trap early_cleanup EXIT
    IMAGE_VERSION=$(sed -n 's/^secmet \([^ ;~]*\).*/\1/p' "$LIVE_DIR/VERSION" 2>/dev/null | head -1)
    [[ -n "$IMAGE_VERSION" ]] || die "$LIVE_DIR/VERSION illisible : version de l'image inconnue"
    # Partition de données déjà montée (bureau, montage à la main) : lue
    # là où elle est ; un second montage en lecture seule serait refusé.
    # Sinon montage en lecture seule sans rejouer son journal (noload) :
    # rien n'est écrit sur la clé.
    DATA_MP="$(findmnt -rno TARGET -S "$(part 2)" 2>/dev/null | head -1 || true)"
    if [[ -n "$DATA_MP" ]]; then
        blocker="$(open_lot_blocker "$DATA_MP" "$IMAGE_VERSION")"
    else
        CHECK_MNT="$(mktemp -d)"
        mount -t ext4 -o ro,noload "$(part 2)" "$CHECK_MNT" \
            || die "partition de données $(part 2) illisible : lots ouverts non vérifiés"
        blocker="$(open_lot_blocker "$CHECK_MNT" "$IMAGE_VERSION")"
        umount "$CHECK_MNT" || die "démontage de $CHECK_MNT impossible"
        rmdir "$CHECK_MNT"; CHECK_MNT=""
    fi
    if [[ -n "$blocker" ]]; then
        die "lot $blocker ouvert : avec l'image secmet $IMAGE_VERSION, il reprendrait sous une autre version. Clôturez-le d'abord (SecMet, bouton Clôturer), puis relancez."
    fi
    trap - EXIT
fi

# Réécriture complète : tout démonter. Système seul : seule la partition 1
# (les données et l'export, peut-être en usage, restent montés).
if [[ "$SYSTEM_ONLY" -eq 1 ]]; then
    to_unmount="$(lsblk -no MOUNTPOINT "$(part 1)" 2>/dev/null | grep . || true)"
else
    to_unmount="$(lsblk -no MOUNTPOINT "$DEV" | grep . || true)"
fi
if [[ -n "$to_unmount" ]]; then
    echo "Démontage : $to_unmount"
    for mp in $to_unmount; do umount "$mp"; done
fi

if [[ "$SYSTEM_ONLY" -eq 0 ]]; then
    echo "Partitionnement de $DEV (toutes les données seront perdues)…"
    if [[ "$ASSUME_YES" -eq 0 ]]; then
        read -r -p "Confirmer la réécriture complète de $DEV ? [oui/N] " answer
        [[ "$answer" == "oui" ]] || { echo "annulé"; exit 1; }
    fi
    wipefs -aq "$DEV"
    # 1 : système (EFI System, GRUB + noyau + squashfs) ; 2 : données ext4 ;
    # 3 : export exFAT (reste) ; 4 : partition d'amorçage BIOS (1 Mio, avant
    # la première partition, qui commence à 2 Mio) où GRUB i386-pc loge son code pour les postes
    # sans UEFI. Attributs GPT : 1 et 2 cachés à Windows (voir set_attrs).
    sfdisk -q "$DEV" <<PART_EOF
label: gpt
start=2MiB, size=6GiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="SECMET-SYS", attrs="$SYS_ATTRS"
size=$DATA_SIZE, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name="SECMET-DATA", attrs="$DATA_ATTRS"
type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7, name="SECMET-EXPORT"
start=1MiB, size=1MiB, type=21686148-6449-6E6F-744E-656564454649, name="BIOS boot"
PART_EOF
    partprobe "$DEV" 2>/dev/null || true; sleep 2
    if [[ -n "$LOOP" ]]; then
        losetup -d "$LOOP"; LOOP="$(losetup -fP --show "$IMAGE_FILE")"; DEV="$LOOP"
    fi
    mkfs.vfat -F32 -n SECMET-SYS "$(part 1)" >/dev/null
    # Pas d'initialisation différée : elle écrirait les tables d'inodes en
    # arrière-plan pendant les premiers démarrages (clé lente, veille et
    # extinction ralenties).
    mkfs.ext4 -q -L SECMET-DATA -E lazy_itable_init=0,lazy_journal_init=0 "$(part 2)"
    # exFAT : étiquette limitée à 11 caractères.
    mkfs.exfat -L SECMET-EXP "$(part 3)" >/dev/null
fi

# --system-only sur une clé d'avant la 0.5.0 : attributs posés sur la table
# existante (sans toucher aux partitions), si elle a bien le schéma attendu.
if [[ "$SYSTEM_ONLY" -eq 1 ]]; then
    names="$(sfdisk -J "$DEV" 2>/dev/null | grep -o '"name": *"[^"]*"' | sed 's/.*"\([^"]*\)"$/\1/' | head -2 | paste -sd' ' -)"
    if [[ "$names" == "SECMET-SYS SECMET-DATA" ]]; then
        sfdisk -q --no-reread --part-attrs "$DEV" 1 "$SYS_ATTRS" && sfdisk -q --no-reread --part-attrs "$DEV" 2 "$DATA_ATTRS" \
            || echo "avertissement : attributs GPT non posés (partitions visibles sous Windows)" >&2
    else
        echo "avertissement : table inattendue ($names), attributs GPT non posés" >&2
    fi
fi

SYS="$(part 1)"; DATA="$(part 2)"
MNT="$(mktemp -d)"
cleanup() {
    umount "$MNT/data" 2>/dev/null || true; umount "$MNT/sys" 2>/dev/null || true
    rmdir "$MNT/data" "$MNT/sys" "$MNT" 2>/dev/null || true
    [[ -n "$LOOP" ]] && losetup -d "$LOOP" 2>/dev/null || true
}
trap cleanup EXIT
mkdir -p "$MNT/sys" "$MNT/data"

# --- Partition système ---------------------------------------------------------
echo "Système : noyau, initrd, squashfs, GRUB…"
mount "$SYS" "$MNT/sys"
rm -rf "$MNT/sys/live" "$MNT/sys/EFI" "$MNT/sys/boot" "$MNT/sys/LICENCES" "$MNT/sys/SYSTEM.sums" "$MNT/sys/SYSTEM.sums.sig"
mkdir -p "$MNT/sys/live" "$MNT/sys/EFI/BOOT" "$MNT/sys/boot/grub"
cp "$LIVE_DIR/vmlinuz" "$LIVE_DIR/initrd.img" "$LIVE_DIR/filesystem.squashfs" "$MNT/sys/live/"
cp "$ROOT_DIR/packaging/live/grub.cfg" "$MNT/sys/boot/grub/grub.cfg"
# Licences et offre de sources de l'image (licences.sh), comme l'image publiée.
[[ -d "$LIVE_DIR/licenses" ]] && cp -r "$LIVE_DIR/licenses" "$MNT/sys/LICENCES"
# UEFI : chaîne signée Debian (shim + grub signé + MokManager) copiée telle
# quelle, lisible avec Secure Boot. grub.cfg aux trois endroits, identiques
# (comme make_key_image.sh) : le grub signé de Debian lit $prefix/grub.cfg
# avec prefix=/EFI/debian, sinon celui de EFI/BOOT ; GRUB BIOS, boot/grub.
if [[ -d "$LIVE_DIR/efi" ]]; then
    cp "$LIVE_DIR/efi/shimx64.efi" "$MNT/sys/EFI/BOOT/BOOTX64.EFI"
    cp "$LIVE_DIR/efi/grubx64.efi" "$MNT/sys/EFI/BOOT/grubx64.efi"
    [[ -f "$LIVE_DIR/efi/mmx64.efi" ]] && cp "$LIVE_DIR/efi/mmx64.efi" "$MNT/sys/EFI/BOOT/"
    mkdir -p "$MNT/sys/EFI/debian"
    cp "$ROOT_DIR/packaging/live/grub.cfg" "$MNT/sys/EFI/BOOT/grub.cfg"
    cp "$ROOT_DIR/packaging/live/grub.cfg" "$MNT/sys/EFI/debian/grub.cfg"
fi
# Modules de GRUB BIOS copiés comme dans l'image publiée (make_key_image.sh),
# même sans grub-install : ils sont listés dans SYSTEM.sums.
if [[ -d "$LIVE_DIR/bios" ]]; then
    mkdir -p "$MNT/sys/boot/grub/i386-pc"
    cp "$LIVE_DIR"/bios/*.mod "$LIVE_DIR"/bios/*.lst "$MNT/sys/boot/grub/i386-pc/"
fi
# BIOS : GRUB i386-pc dans le secteur d'amorçage et la partition d'amorçage
# BIOS (postes anciens sans UEFI). Une clé plus ancienne sans cette
# partition reste UEFI seule.
if [[ -d "$LIVE_DIR/bios" ]] && command -v grub-install >/dev/null 2>&1; then
    if ! grub-install --target=i386-pc --boot-directory="$MNT/sys/boot" \
        --directory="$LIVE_DIR/bios" "$DEV" >/tmp/secmet-grub-bios.log 2>&1; then
        echo "avertissement : GRUB BIOS non installé (UEFI seul) : $(tail -1 /tmp/secmet-grub-bios.log)" >&2
    fi
fi
# Empreintes du système et leur signature par la clé de version (livrable
# d'une release : dist/live/SYSTEM.sums et SYSTEM.sums.sig, Annexe M §M.3),
# vérifiées à chaque démarrage par secmet-image-check. Les fichiers copiés
# ci-dessus sont ceux de l'image publiée, octet pour octet. Sans elles
# (construction locale), la clé se déclare « non signée ».
if [[ -f "$LIVE_DIR/SYSTEM.sums" ]]; then
    cp "$LIVE_DIR/SYSTEM.sums" "$MNT/sys/"
    [[ -f "$LIVE_DIR/SYSTEM.sums.sig" ]] && cp "$LIVE_DIR/SYSTEM.sums.sig" "$MNT/sys/"
    if command -v sha256sum >/dev/null 2>&1 \
        && ! (cd "$MNT/sys" && grep -v '^#' SYSTEM.sums | sha256sum -c --quiet --strict >/dev/null 2>&1); then
        echo "avertissement : la partition système ne correspond pas à $LIVE_DIR/SYSTEM.sums (la clé se déclarera altérée)" >&2
    fi
fi
sync
umount "$MNT/sys"

# --- Partition de données ------------------------------------------------------
echo "Données : dossiers et clé de signature…"
mount "$DATA" "$MNT/data"
# Schéma de propriétés (Annexe M) : racine root 0755, dossiers de l'opérateur
# (uid 1000 dans l'image, dont app/ pour les mises à jour conservées),
# vault réservé au helper (root 0700).
chown root:root "$MNT/data"; chmod 755 "$MNT/data"
for d in config logs lots archive app; do
    mkdir -p "$MNT/data/$d"; chown 1000:1000 "$MNT/data/$d"; chmod 700 "$MNT/data/$d"
done
mkdir -p "$MNT/data/vault"; chown root:root "$MNT/data/vault"; chmod 700 "$MNT/data/vault"
# Magasin livré avec l'image (livrable d'une version dont le système est
# repris d'une release précédente, bundle_live.sh) : versions signées que
# secmet-app-update déploie au démarrage.
if [[ -d "$LIVE_DIR/app" ]]; then
    cp -r "$LIVE_DIR/app/." "$MNT/data/app/"
    chown -R 1000:1000 "$MNT/data/app"
    echo "  magasin app/ : $(ls "$LIVE_DIR/app" | tr '\n' ' ')"
fi
KEY="$MNT/data/config/attestation-key.hex"
if [[ ! -f "$KEY" ]]; then
    RELEASE_BIN="$ROOT_DIR/target/release/secmet-release"
    [[ -x "$RELEASE_BIN" ]] || die "$RELEASE_BIN absent : cargo build --release -p secmet-attest"
    # Même format que la clé créée par l'application au premier certificat.
    "$RELEASE_BIN" keygen "$KEY" | sed 's/^/  /'
    chown 1000:1000 "$KEY" "${KEY%.hex}.pub"
fi
PUBKEY="$(tr -d '[:space:]' < "${KEY%.hex}.pub")"
KEY_ID="$(printf '%s' "$PUBKEY" | xxd -r -p | sha256sum | cut -c1-16)"
if [[ ! -f "$MNT/data/config/settings.json" ]]; then
    printf '{\n  "language": "fr",\n  "check_updates": true\n}\n' > "$MNT/data/config/settings.json"
    chown 1000:1000 "$MNT/data/config/settings.json"
fi
sync
umount "$MNT/data"

echo
echo "Clé SecMet prête sur ${IMAGE_FILE:-$DEV}."
echo "  Clé publique de signature des certificats : $PUBKEY"
echo "  key_id : $KEY_ID — à enregistrer chez le client (Annexe M §M.6)."
echo "  Mot de passe opérateur : celui de l'image (build_live.sh, SECMET_OPERATOR_PASSWORD)."
