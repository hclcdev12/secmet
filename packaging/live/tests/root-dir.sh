#!/usr/bin/env bash
# Test de root-dir.sh (overlay, usr/local/lib/secmet) : un script root de la
# clé n'écrit jamais à travers un lien posé par l'opérateur dans logs/
# (audit de sécurité du 2026-12-07, H1). Hors de la clé, sans root : le
# « propriétaire attendu » est l'utilisateur du test (SECMET_ROOT_UID), un
# autre uid simule un dossier qui n'est pas à root.
#
# usage : packaging/live/tests/root-dir.sh        (code 0 si tout passe)
set -euo pipefail
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
LIB="$ROOT_DIR/packaging/live/overlay/usr/local/lib/secmet/root-dir.sh"
T="$(mktemp -d "${TMPDIR:-/tmp}/secmet-root-dir-XXXXXX")"
trap 'rm -rf "$T"' EXIT
failures=0
check() { # <cas> <attendu> <obtenu>
    if [ "$2" = "$3" ]; then echo "  ok   $1"; else echo "  ÉCHEC $1 : attendu « $2 », obtenu « $3 »"; failures=$((failures + 1)); fi
}
export SECMET_ROOT_UID
SECMET_ROOT_UID=$(id -u)
# enter <data> : écrit « x » dans logs/system/f à la manière des scripts,
# affiche « écrit » ou « refusé ».
enter() {
    # shellcheck source=packaging/live/overlay/usr/local/lib/secmet/root-dir.sh
    ( . "$LIB"; secmet_enter_root_dir "$1" logs system && echo x > f && echo écrit ) 2>/dev/null || echo refusé
}
fresh() {
    rm -rf "$T/data" "$T/victim"
    mkdir -p "$T/data/logs" "$T/victim"
    chmod 755 "$T/data/logs"
}

echo "root-dir"
fresh
check "dossier absent : créé, écriture" "écrit" "$(enter "$T/data")"
check "créé en 0755 (lisible par l'opérateur)" "755" "$(stat -c %a "$T/data/logs/system")"
check "fichier écrit dedans" "x" "$(cat "$T/data/logs/system/f")"
check "dossier existant : écriture" "écrit" "$(enter "$T/data")"

fresh
ln -s "$T/victim" "$T/data/logs/system"
check "logs/system lien vers un dossier : refus" "refusé" "$(enter "$T/data")"
check "rien écrit dans la cible du lien" "0" "$(ls "$T/victim" | wc -l)"

fresh
rm -rf "$T/data/logs"
ln -s "$T/victim" "$T/data/logs"
mkdir "$T/victim/system"
check "logs lien vers ailleurs : refus" "refusé" "$(enter "$T/data")"
check "rien écrit sous la cible de logs" "0" "$(ls "$T/victim/system" | wc -l)"

fresh
touch "$T/data/logs/system"
check "logs/system fichier : refus" "refusé" "$(enter "$T/data")"

fresh
mkdir -m 777 "$T/data/logs/system"
chmod 777 "$T/data/logs/system"
check "logs/system inscriptible par tous : refus" "refusé" "$(enter "$T/data")"
chmod 775 "$T/data/logs/system"
check "logs/system inscriptible par le groupe : refus" "refusé" "$(enter "$T/data")"

fresh
mkdir -m 755 "$T/data/logs/system"
check "logs/system d'un autre propriétaire : refus" "refusé" "$(SECMET_ROOT_UID=4242 enter "$T/data")"

fresh
# shellcheck source=packaging/live/overlay/usr/local/lib/secmet/root-dir.sh
check "composant « .. » : refus" "refusé" "$( ( . "$LIB"; secmet_enter_root_dir "$T/data" logs .. && echo écrit ) 2>/dev/null || echo refusé)"
# shellcheck source=packaging/live/overlay/usr/local/lib/secmet/root-dir.sh
check "composant avec / : refus" "refusé" "$( ( . "$LIB"; secmet_enter_root_dir "$T/data" logs/system && echo écrit ) 2>/dev/null || echo refusé)"

fresh
rm -rf "$T/data/logs"
check "logs absent : refus, rien créé" "refusé" "$(enter "$T/data")"
check "logs jamais créé par root" "absent" "$([ -e "$T/data/logs" ] && echo présent || echo absent)"

if [ "$failures" -gt 0 ]; then
    echo "root-dir : $failures échec(s)"
    exit 1
fi
echo "root-dir : tous les cas passent"
