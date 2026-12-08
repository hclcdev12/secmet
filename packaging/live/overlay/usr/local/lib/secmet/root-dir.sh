# Clé SecMet : dossier où un script root peut écrire sans risque (audit de
# sécurité du 2026-12-07, H1). À sourcer (sh).
#
# La partition de données appartient à root (0755), mais config/, logs/,
# lots/ et app/ appartiennent à l'opérateur : il peut y remplacer un
# dossier ou un fichier par un lien symbolique. Un script root qui écrit
# « $DATA/logs/system/x » suivrait ce lien (/etc/ld.so.preload…) et
# donnerait root à l'opérateur.
#
# secmet_enter_root_dir <racine> <sous-dossier>… place le shell courant DANS
# le dossier <racine>/<sous-dossier>/…, en créant le dernier au besoin, et seulement
# si :
#   - chaque étape est un vrai dossier à l'emplacement attendu (chemin
#     physique vérifié après `cd -P` : aucun lien suivi) ;
#   - le dossier final appartient à root et n'est inscriptible ni par son
#     groupe ni par les autres : personne d'autre n'y crée de lien.
# Le dossier courant reste ce dossier-là même si un parent est renommé
# ensuite : écrire ensuite en chemins RELATIFS seulement. Code 1 et
# dossier courant indéterminé sinon : appeler dans un sous-shell.
#
# <racine> est un dossier de root (point de montage de la partition de
# données). SECMET_ROOT_UID : tests seulement (propriétaire attendu).
secmet_enter_root_dir() {
    _srd_uid=${SECMET_ROOT_UID:-0}
    cd -P -- "$1" 2>/dev/null || return 1
    _srd_want=$(pwd -P)
    shift
    _srd_n=$#
    for _srd_part in "$@"; do
        _srd_n=$((_srd_n - 1))
        case "$_srd_part" in
            "" | . | .. | */*) return 1 ;;
        esac
        _srd_want="$_srd_want/$_srd_part"
        # Seul le dernier dossier est créé, par root, en 0755 (journaux
        # lisibles par l'opérateur, pour une demande d'assistance) ; le
        # mkdir échoue sans rien suivre si le nom existe déjà (dossier,
        # fichier ou lien). Un dossier intermédiaire absent n'est jamais
        # créé : il appartient à l'opérateur (logs/).
        [ "$_srd_n" -eq 0 ] && mkdir -m 755 -- "$_srd_part" 2>/dev/null
        cd -P -- "$_srd_part" 2>/dev/null || return 1
        [ "$(pwd -P)" = "$_srd_want" ] || return 1
    done
    _srd_stat=$(stat -c '%u %a' . 2>/dev/null) || return 1
    [ "${_srd_stat% *}" = "$_srd_uid" ] || return 1
    # Ni groupe ni autres en écriture (bits 020 et 002).
    case "${_srd_stat#* }" in
        *[2367]? | *[2367]) return 1 ;;
    esac
    return 0
}
