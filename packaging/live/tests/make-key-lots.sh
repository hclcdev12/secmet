#!/usr/bin/env bash
# open_lot_blocker de secmet-make-key.sh (--system-only, audit de logique du
# 2026-12-08, M10) : quels lots ouverts empêchent de réécrire le système.
# Sans root ni clé : la fonction est extraite du script et lancée sur des
# dossiers de données factices.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$HERE/../secmet-make-key.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
eval "$(sed -n '/^# >>> open_lot_blocker/,/^# <<< open_lot_blocker/p' "$SCRIPT")"
declare -F open_lot_blocker >/dev/null || { echo "open_lot_blocker introuvable"; exit 1; }

failures=0
check() { # <description> <attendu> <obtenu>
    if [[ "$2" == "$3" ]]; then echo "  ok   $1"
    else echo "  ÉCHEC $1 : attendu « $2 », obtenu « $3 »"; failures=$((failures + 1)); fi
}
fresh() { rm -rf "$T/data"; mkdir -p "$T/data/lots" "$T/data/app"; }
lot() { # <id> <statut> <version>
    mkdir -p "$T/data/lots/$1"
    printf '{\n  "version": 1,\n  "id": "%s",\n  "software": "secmet %s",\n  "status": "%s",\n  "next_entry_id": 1\n}\n' \
        "$1" "$3" "$2" > "$T/data/lots/$1/lot.json"
}

echo "make-key --system-only : lots ouverts"
fresh
check "aucun lot" "" "$(open_lot_blocker "$T/data" 0.6.8)"
lot L-20261201-AAAA closed 0.6.6
lot L-20261202-BBBB abandoned 0.6.5
check "lots clôturés ou abandonnés : rien" "" "$(open_lot_blocker "$T/data" 0.6.8)"
lot L-20261203-CCCC open 0.6.8
check "lot ouvert sous la version de l'image" "" "$(open_lot_blocker "$T/data" 0.6.8)"

fresh
lot L-20261203-CCCC open 0.6.7
check "lot ouvert sous une version plus ancienne" "L-20261203-CCCC (secmet 0.6.7)" "$(open_lot_blocker "$T/data" 0.6.8)"
mkdir -p "$T/data/app/0.6.7"
check "plus ancienne, même rangée dans app/ (l'image l'emporte)" "L-20261203-CCCC (secmet 0.6.7)" "$(open_lot_blocker "$T/data" 0.6.8)"

fresh
lot L-20261203-CCCC open 0.6.10
check "plus récente, absente de app/" "L-20261203-CCCC (secmet 0.6.10)" "$(open_lot_blocker "$T/data" 0.6.9)"
mkdir -p "$T/data/app/0.6.10"
check "plus récente et rangée dans app/ (redéployée)" "" "$(open_lot_blocker "$T/data" 0.6.9)"
rm -rf "$T/data/app/0.6.10"; ln -s /tmp "$T/data/app/0.6.10"
check "app/<version> en lien : non compté" "L-20261203-CCCC (secmet 0.6.10)" "$(open_lot_blocker "$T/data" 0.6.9)"

fresh
mkdir -p "$T/data/lots/L-20261204-DDDD"
echo "illisible" > "$T/data/lots/L-20261204-DDDD/lot.json"
check "lot.json illisible : bloquant" "L-20261204-DDDD (secmet ?)" "$(open_lot_blocker "$T/data" 0.6.8)"
fresh
mkdir -p "$T/data/lots/L-20261204-DDDD"
ln -s /etc/hostname "$T/data/lots/L-20261204-DDDD/lot.json"
check "lot.json en lien : bloquant, jamais suivi" "L-20261204-DDDD (secmet ?)" "$(open_lot_blocker "$T/data" 0.6.8)"

if [[ "$failures" -gt 0 ]]; then
    echo "make-key-lots : $failures échec(s)"
    exit 1
fi
echo "make-key-lots : tous les cas passent"
