#!/usr/bin/env bash
# Page de la release GitHub (Markdown, sur la sortie standard) : d'abord quoi
# télécharger selon ce qu'on veut faire, puis les nouveautés (notes du tag
# annoté), la vérification, et les autres fichiers repliés.
#
# usage : packaging/release-notes.sh <version> <dépôt owner/nom> <tag> \
#           <key_id> <clé publique hex> [notes du tag (fichier)] [release reprise]
# Le dernier argument, s'il est donné, nomme la release dont le système de
# la clé USB est repris tel quel (cadence « reuse » de package.yml).
set -euo pipefail
v=$1 repo=$2 tag=$3 key_id=$4 public_key=$5 tag_notes=${6:-} reused=${7:-}
dl="https://github.com/$repo/releases/download/$tag"
doc="https://github.com/$repo/blob/$tag/docs"
link() { printf '[%s](%s/%s)' "$1" "$dl" "$1"; }

cat <<EOF
## Télécharger

| Je veux… | Windows | Linux |
|---|---|---|
| **Fabriquer une clé USB SecMet** (démarrer les portables à effacer) | $(link "secmet-key-writer_${v}_x86_64.exe") | $(link "secmet-key-writer_${v}_x86_64.AppImage") |
| **Installer SecMet sur un poste** (banc d'effacement) | — | Ubuntu 24.04, Debian 13 : $(link "secmet_${v}.ubuntu24.04_amd64.deb")<br>Ubuntu 22.04, Debian 12 : $(link "secmet_${v}.ubuntu22.04_amd64.deb")<br>Fedora 44 et 45 : $(link "secmet-${v}-1.fc44.x86_64.rpm")<br>Autre distribution : $(link "SecMet_${v}_x86_64.AppImage") |
| **Regrouper les certificats** de plusieurs clés en un seul livrable | $(link "secmet-consolidate_${v}_x86_64.exe") | $(link "secmet-consolidate_${v}_x86_64.AppImage") |

- **Clé USB** : SecMet Clé USB télécharge l'image de la clé, vérifie sa signature, l'écrit puis la relit. Clé de 16 Go ou plus, entièrement effacée. Pas à pas : [Fabriquer sa clé]($doc/Fabriquer_sa_cle.md).
- **Mises à jour** : SecMet, sur un poste comme sur une clé, annonce lui-même les nouvelles versions (point jaune sur les Réglages, **Installer la mise à jour**). Une clé en service n'a pas à être réécrite.
- Sous Windows, au premier lancement, SmartScreen avertit : *Informations complémentaires* → *Exécuter quand même*. Sous Linux, rendre l'AppImage exécutable (\`chmod +x\`, ou Propriétés → Autoriser l'exécution).

EOF

if [[ -n $tag_notes && -s $tag_notes ]]; then
    printf '## Nouveautés de la %s\n\n' "$v"
    cat "$tag_notes"
    printf '\n\n'
fi
if [[ -n $reused ]]; then
    # shellcheck disable=SC2016 # accents graves : code Markdown, pas de substitution
    printf 'Clé USB : système repris tel quel de la release %s (aucun fichier du système de la clé modifié depuis) ; SecMet %s est dans le magasin `app/%s` de la partition de données et déployée au démarrage.\n\n' "$reused" "$v" "$v"
fi

cat <<EOF
## Vérifier l'authenticité

Chaque fichier de cette page est listé avec son empreinte dans \`SHA256SUMS\`, signé par la clé de version SecMet (\`SHA256SUMS.sig\`, key_id \`$key_id\`). SecMet Clé USB et les mises à jour de SecMet font ce contrôle d'eux-mêmes. À la main, dans le dossier des fichiers téléchargés :

\`\`\`
./secmet-release_${v}_x86_64 verify . --trust $public_key --file <fichier>
\`\`\`

<details>
<summary>Autres fichiers (fabrication manuelle, outils en ligne de commande)</summary>

- $(link "secmet-key_${v}_x86_64.img.xz") : image de la clé USB, à écrire avec Raspberry Pi Imager, Rufus ou \`dd\` si SecMet Clé USB n'est pas utilisable ([Fabriquer sa clé]($doc/Fabriquer_sa_cle.md)).
- $(link "secmet-live_${v}_x86_64.tar") : livrable de fabrication de la clé (image, \`secmet-make-key.sh\`, \`secmet-release\`), dont la mise à jour du seul système d'une clé (\`--system-only\`, données et clé de signature gardées).
- $(link "secmet-key_${v}_x86_64.packages.tar") : paquets du système de la clé (Debian 13), pour l'examen des sources et des licences.
- $(link "secmet-${v}-1.fc42.x86_64.rpm") : Fedora 42, publié le temps de la transition.
- $(link "secmet-verify_${v}_x86_64") : vérification d'un certificat ou d'un manifeste de lot ; $(link "secmet-release_${v}_x86_64") : vérification d'une release. Binaires Linux autonomes (\`chmod +x\`), aussi présents dans l'AppImage (\`./SecMet_${v}_x86_64.AppImage verify …\`, \`… release …\`) et dans les paquets.
- \`SHA256SUMS\`, \`SHA256SUMS.sig\`, \`latest.json\` : empreintes et annonce de version signées, lues par les mises à jour.

</details>
EOF
