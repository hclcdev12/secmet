# Annexe M — Clé live et lots persistants

> Documentation SecMet — v0.6.7
>
> **Statut** : **réalisée** (versions 0.3.4 à 0.4.0, complétée jusqu'à la 0.6.7 : clé sur Debian 13 en 0.5.0, SecMet Regroupement en 0.6.0, livrables rangés par type en 0.6.2, corrections de l'audit du 2026-12-01 en 0.6.3 à 0.6.5), sauf ce qui est classé hors périmètre (§M.10). La clé est publiée avec chaque release sous forme d'image prête à écrire (`secmet-key_<version>_x86_64.img.xz`), avec l'outil d'écriture SecMet Clé USB ([Fabriquer sa clé](../Fabriquer_sa_cle.md)). Les écarts restants entre la spécification initiale et le produit sont signalés dans le texte.

---

## M.1 Besoin

Le client récupère des **lots de laptops**. Leurs disques ne sont pas forcément démontés : le laptop démarre sur une **clé USB SecMet**, efface son disque interne, puis s'éteint ; l'opérateur passe au laptop suivant avec la même clé. Un **lot** couvre ainsi plusieurs machines traitées successivement. À la fin, l'opérateur clôture le lot et obtient un **certificat groupé** couvrant toutes les machines.

L'état du lot ne peut pas vivre en mémoire (chaque laptop redémarre la clé) ni sur le réseau (souvent absent) : il voyage **avec la clé**, sur une partition de données persistante.

## M.2 Décisions v1

| Sujet | Décision |
|-------|----------|
| Système de la clé | Debian 13 (trixie) minimal depuis l'image 0.5.0 (Ubuntu 24.04 jusqu'à la 0.4.1 ; changement décidé pour la chaîne Secure Boot, signée par les autorités Microsoft 2011 et 2023), noyau Debian signé, **bureau XFCE dépouillé** (gestionnaire de fichiers, terminal dans le menu, lecteur PDF Zathura, réglages réseau, extinction) avec connexion automatique, SecMet lancée maximisée au démarrage ; SecMet installé depuis le `.deb` construit sur Debian 13 (`debian13`, pas d'AppImage, pas de FUSE), puis mis à jour par les `.deb` Ubuntu 24.04 publiés, qui s'y installent tels quels (glibc 2.41 sur la clé, 2.39 requise). Choix validé : le bureau est la solution la plus simple pour l'opérateur, car il garde des issues (relire un PDF, brancher le réseau, éteindre) sans rien imposer |
| Droits administrateur | **Conservés** : le mot de passe PolicyKit du compte `secmet` est demandé comme sur le banc. L'image publiée est construite avec le mot de passe par défaut `secmet`, identique sur toutes les clés et public ; un mot de passe propre demande une image construite avec `SECMET_OPERATOR_PASSWORD` ([packaging/live/README.md](../../packaging/live/README.md)) |
| Lot et clé | **Un lot = une clé**. Plusieurs clés sur un même lot : évolution ultérieure (§M.10) |
| Données de travail | Partition **ext4** dédiée sur la clé (journal du lot, journaux, attestations, PDF, clé de signature, réglages) |
| Livrables | Partition **exFAT** d'export, lisible sous Windows et macOS, remplie à la clôture du lot |
| Clé de signature des certificats | **Une par clé USB**, stockée sur la partition de données ; clé publique enregistrée chez le client à la fabrication |
| Identité de la machine sur un lot | Une seule machine : bloc « machine » comme aujourd'hui ; plusieurs machines : bloc remplacé par « Machines traitées : N » et numéro de série du laptop sur chaque ligne du tableau |

## M.3 Structure de la clé

Table de partitions **GPT** :

| Partition | Type GPT | Format | Étiquette | Contenu |
|-----------|----------|--------|-----------|---------|
| 1 (6 Gio) | EFI System | FAT32 | `SECMET-SYS` | Système live en lecture seule : `live/` (noyau, initrd, squashfs), chargeur signé pour Secure Boot (`EFI/BOOT`), GRUB BIOS (`boot/grub`) |
| 2 (4 Gio) | Linux filesystem | ext4 | `SECMET-DATA` | Données de travail (ci-dessous) |
| 3 (1 Gio dans l'image publiée, agrandie au premier démarrage) | Microsoft basic data | exFAT | `SECMET-EXP` (nom GPT `SECMET-EXPORT` ; l'exFAT limite l'étiquette de volume à 11 caractères) | Livrables des lots clôturés |
| 4 (1 Mio, placée avant la partition 1) | BIOS boot | — | — | Code de GRUB pour les postes sans UEFI |

- **ext4 pour les données de travail** : journal du système de fichiers (robustesse aux coupures), droits Unix (`0600` sur la clé de signature). exFAT n'a ni l'un ni l'autre.
- **Windows** ne lit pas l'ext4 : jusqu'à la 0.4.x, à l'insertion de la clé, il proposait une ou plusieurs fois de **formater** le disque et montait `SECMET-SYS` avec une lettre. Depuis la 0.5.0, les partitions 1 et 2 portent des **attributs GPT** qui les cachent à Windows : `SECMET-SYS` `GUID:60,62,63` (lecture seule, masquée, sans lettre de lecteur), `SECMET-DATA` `GUID:62,63` (masquée, sans lettre) ; `SECMET-EXP` n'en a aucun et reste la seule partition visible, avec une lettre. Ils sont posés partout où la table est écrite : `make_key_image.sh` (image publiée), `secmet-make-key.sh` (y compris `--system-only`, sur la table existante d'une clé plus ancienne) et SecMet Clé USB (complétion de la GPT, `crates/secmet-key-writer/src/gpt.rs`, qui les ajoute aussi en écrivant une image antérieure à la 0.5.0). Les bits 48 à 63 sont propres au type de partition : le firmware (UEFI §5.3.3), GRUB et Linux les ignorent (montage par étiquette, `secmet-first-boot`, live-boot) ; pour systemd, le bit 63 signifie « pas de montage automatique », sans effet ici. Le bit 1 (« No Block IO Protocol ») n'est jamais posé : le firmware ignorerait la partition. `secmet-first-boot` conserve les attributs en agrandissant l'export (`sfdisk -N` ne change que la partition 3). **Limite** : un programme administrateur peut les retirer (`diskpart`, `gpt attributes=0`) ; la mesure protège de l'accident et d'un programme sans droits administrateur. L'effet de ces bits sur une ESP et une partition Linux d'un support **amovible** n'est pas documenté par Microsoft : à confirmer dans la VM Windows 11 (si Windows ne présente toujours que l'invite « formater », répondre **Annuler** comme avant).
- **Fabrication (réalisé)** : `make live` construit l'image dans un conteneur privilégié (`packaging/live/` : debootstrap Debian 13, noyau Debian signé, `live-boot`, XFCE dépouillé, LightDM en connexion automatique, SecMet depuis le `.deb` du dépôt, opérateur `secmet`) ; `make live-key DEV=/dev/sdX` (`secmet-make-key.sh`) crée les quatre partitions, installe GRUB (chaîne UEFI signée Debian pour Secure Boot, et BIOS), initialise la partition de données avec le schéma de propriétés, crée la clé de signature et affiche son `key_id`. Détail dans [packaging/live/README.md](../../packaging/live/README.md).
- **Image prête à écrire (réalisé 2026-11-06)** : chaque release publie aussi `secmet-key_<version>_x86_64.img.xz` (`make live-dist`), la même clé sous forme de fichier image GPT (système 6 Gio, données 4 Gio, export 1 Gio, GRUB UEFI signé et BIOS), à écrire avec SecMet Clé USB (outil graphique publié avec la release, qui vérifie la signature de l'image avant de l'écrire, réalisé 2026-11-10) ou telle quelle avec Raspberry Pi Imager, Rufus ou `dd` : pas de Linux chez l'opérateur ([Fabriquer sa clé](../Fabriquer_sa_cle.md)). L'image ne contient **aucune clé de signature** ; au premier démarrage, `secmet-first-boot` en crée une sur la partition de données (clé publique et `key_id` au journal) et agrandit la partition d'export jusqu'au bout de la clé. Environ 850 Mo compressés, 11 Go écrits. Quand le système de la clé n'a pas changé entre deux versions, l'image de la release précédente est reprise avec la nouvelle version dans son magasin `app/`, déployée au démarrage (Annexe N, §N.7, « deux cadences »).
- **Auto-contrôle du système (0.5.0)** : à la racine de `SECMET-SYS`, `SYSTEM.sums` donne l'empreinte SHA-256 de chaque fichier du système (`live/` : noyau, initrd, squashfs ; `EFI/` : shim, GRUB, MokManager, `grub.cfg` ; `boot/grub/grub.cfg` et les modules de GRUB BIOS `boot/grub/i386-pc/`), au format de `sha256sum`, calculée par `make_key_image.sh` sur les fichiers tels que la partition les contient (`packaging/live/system-sums.sh`) ; la police de GRUB n'en fait pas partie. `SYSTEM.sums.sig` est sa signature par la **clé de version**, posée par la CI au moment de publier, dans le travail `publish` de `package.yml`, seul à lire la clé (`packaging/live/seal_system.sh`, étiquette de domaine `system` dans `secmet-attest`, même mécanisme que `SHA256SUMS` ; pas de nouvelle clé, aucune signature à la main). À chaque démarrage, en tâche de fond (`secmet-image-check.service`, priorité minimale), `secmet-release verify-system` vérifie la signature avec la clé de version, chaque empreinte, et qu'aucun fichier n'a été ajouté sous `EFI/` ni `live/` ; verdict au journal, rapport dans `/run/secmet-image/system-integrity.json` et `logs/system/image-check.json` : `ok`, `altered` (fichier modifié, absent ou ajouté, signature invalide ou d'une autre clé), `unsigned` (clé d'avant la 0.5.0, image construite localement ou candidate `-rc`, qui ne passent pas par la publication), `unavailable` (clé retirée après un démarrage `toram`) ou `error`. SecMet en tire une **réserve** dans chaque certificat (`erasure.caveats`, donc PDF, JSON signé et QR, sans changement de schéma) : « système de la clé USB altéré … » ou « intégrité du système de la clé USB non vérifiée … », et un **bandeau rouge** si l'image est altérée. L'effacement n'est jamais bloqué : une version modifiée doit fonctionner (GPL), ses certificats le disent. Image reprise (« deux cadences ») : la partition système et sa signature sont reprises telles quelles, `refresh_live.sh` les vérifie avant toute reprise. Une clé fabriquée par `secmet-make-key.sh` depuis le livrable `.tar` reçoit les mêmes `SYSTEM.sums` et `SYSTEM.sums.sig` (même fichiers, octet pour octet ; `grub-install` ajoute `core.img` sous `boot/grub/i386-pc`, toléré). **Limite** : le vérificateur (`secmet-image-check`, `secmet-release`) fait partie du système qu'il vérifie. Il détecte la corruption et l'altération naïve (un programme sous Windows qui modifie `grub.cfg` ou l'initrd), pas un attaquant ciblé qui modifie aussi le vérificateur. Non couverts : la partition « BIOS boot » (`core.img`, que `grub-install` produit différemment sur une clé fabriquée par `secmet-make-key.sh`) et le secteur 0 (MBR protecteur, complété par SecMet Clé USB). L'intégrité réelle demanderait une chaîne de démarrage mesurée (shim propre, image noyau unifiée, dm-verity), hors de portée de la 0.5.0 ; l'option `verify-checksums` de live-boot n'apporte rien (sommes non signées).
- **Mise à jour du système** : le script réécrit **la partition 1 seulement** ; les partitions 2 et 3 (lot en cours, clé de signature, livrables) sont conservées. Voir l'[Annexe N](Annexe_N_mises_a_jour.md).

### Arborescence de `SECMET-DATA`

```
SECMET-DATA/                     # racine : root, 0755 (jamais inscriptible par l'opérateur)
├── vault/                       # root, 0700 : mots de passe ATA en attente (helper)
├── logs/                        # opérateur ; sessions, rapports et certificats hors lot
│   └── system/                  # root (0700 ou 0755) : journaux de démarrage, image-check.json, app-update-*.log
├── config/                      # opérateur
│   ├── settings.json            # langue, logo, opérateur, passes HDD
│   ├── pdf-logo.jpg
│   ├── attestation-key.hex      # clé privée de la clé USB (0600)
│   ├── attestation-key.pub      # clé publique, témoin qu'une clé a existé
│   ├── key-history.json         # clés créées par l'application (key_id, remplacement)
│   └── trusted-keys
├── lots/<LOT-ID>/               # lot ouvert
│   ├── lot.json                 # état du lot
│   ├── journal.ndjson           # entrées chaînées (§M.4)
│   ├── certificates/            # PDF et attestations JSON par machine
│   └── sessions/                # journaux de session par machine
├── archive/<LOT-ID>/            # lots clôturés, en lecture seule
└── app/                         # versions de SecMet téléchargées (Annexe N)
```

**Écritures de root sur la partition (0.6.8, audit de sécurité du 2026-12-07, H1)** : `logs/`, `config/`, `lots/` et `app/` appartiennent à l'opérateur, qui peut y remplacer un dossier ou un fichier par un lien symbolique. Les scripts root de la clé (`secmet-journal-save`, `secmet-image-check`, `secmet-app-update`) n'écrivent donc que dans `logs/system`, vérifié par `secmet_enter_root_dir` (`/usr/local/lib/secmet/root-dir.sh`) : chemin physique attendu (aucun lien suivi), propriété de root, aucune écriture pour le groupe ni les autres ; écriture ensuite en chemins relatifs dans ce dossier. Sinon rien n'est copié et le journal le dit. `secmet-app-update` recopie chaque version de `app/` dans un dossier de root sous `/run` (liens non recopiés), la vérifie et la déploie depuis cette copie. La clé de signature est créée au premier démarrage sous l'identité de l'opérateur (`setpriv`), plus par root ; `secmet-release keygen` et l'application écrivent la `.pub` par fichier temporaire exclusif puis renommage, jamais à travers un lien.

### Dossier de données configurable (réalisé)

La variable **`SECMET_DATA_DIR`** (chemin absolu, renseignée par la session live) place toutes les données de l'application dans le dossier indiqué : `config/` (réglages, logo, `attestation-key.hex`, `trusted-keys`, `update-state.json`) `logs/` (sessions, rapports et certificats hors lot), `lots/`, `archive/` et `app/`. Sans la variable, le comportement historique (`~/.config/secmet`, `~/.secmet_logs`) est inchangé, et la migration depuis `shred-graphique` n'est tentée que dans ce cas. `secmet-verify` lit aussi la clé publique de `SECMET_DATA_DIR/config/`. Tout chemin de données passe par `src/paths.rs` (`layout()`).

**Coffre ATA sur la clé (réalisé)** : le coffre des mots de passe ATA posés par SecMet (`/var/lib/secmet/ata-security/`, côté root) serait en mémoire sur un système live, et un SECURITY ERASE interrompu par une coupure laisserait le disque verrouillé avec un mot de passe perdu. Le helper utilise donc `SECMET-DATA/vault/` sur le système de la clé (marqueur `/usr/local/bin/secmet-live`, présent seulement dans l'image), à condition que le dossier soit sûr. Depuis la 0.6.8 (audit de sécurité du 2026-12-07, H2), la partition est celle montée au point fixe `/media/secmet-data` (posé par fstab et `secmet-key-mounts`, hors de portée d'udisks), et, si le support live est un disque, une partition de ce même disque : l'étiquette `SECMET-DATA` seule désignait n'importe quel système de fichiers monté sous ce nom, y compris une image fabriquée. Les fichiers du coffre sont ouverts sans suivre de lien (`O_NOFOLLOW`, fichier temporaire en création exclusive) et nommés par l'encodage hexadécimal du numéro de série (L6 : « AB-1 », « AB_1 » et « AB 1 » partageaient un fichier) ; un mot de passe enregistré sous l'ancien nom reste relu. Sur un poste installé, une clé branchée n'est qu'un disque parmi d'autres : le coffre reste sur le poste, sinon un mot de passe posé pendant la présence de la clé serait introuvable une fois la clé retirée. Conditions sur la clé : racine du montage propriété de root et non inscriptible par d'autres, `vault/` ni lien symbolique ni propriété d'un utilisateur, mode `0700` (créé ainsi par le helper). Sinon, sur la clé, le coffre est **indisponible** (depuis la 0.6.8 ; avant, repli sur `/var/lib`, en mémoire) : l'étape ATA Security est refusée avant de poser le moindre mot de passe et le plan passe à son repli, plutôt que de risquer un disque verrouillé par un mot de passe perdu. Aucune information du client n'entre dans ce choix. D'où le schéma de propriétés ci-dessous, à respecter par `secmet-make-key`.

## M.4 Cycle de vie d'un lot

> **Réalisé** : modèle (`src/lot.rs` : `lot.json`, journal chaîné `journal.ndjson`, écritures sûres, reprise, doublons, clôture, archivage), manifeste signé (`secmet-attest::manifest`, `reconcile`), rendu du PDF groupé à partir d'attestations déjà signées, **règle d'identité du PDF** (§M.5) et **interface** (`src/ui/lot_ui.rs`) : dialogue au démarrage (Continuer / Clôturer / Nouveau, ou Ouvrir / Sans lot), bandeau de lot avec bouton Clôturer, contrôle de doublon avant l'effacement (Remplacer / Ajouter quand même / Annuler), entrée écrite au lancement, certificats générés automatiquement en fin d'effacement dans `lots/<id>/certificates/` (opérateur du lot, une page par disque), clôture (PDF groupé, manifeste signé, copie sur `SECMET-EXP` si montée **et seulement depuis la clé live** : sur un poste installé, une clé branchée n'est qu'un disque parmi d'autres et les livrables restent dans l'archive du poste, archivage). Le mode lot est toujours actif avec `SECMET_DATA_DIR` (clé live) et activable sur un poste installé par le réglage « Mode lot » ; chaque lot porte une **portée** enregistrée à l'ouverture : `machines` (clé live : une entrée par portable, doublon = même série DMI ou mêmes disques) ou `disks` (poste installé : la machine est toujours le banc, une entrée par session de disques, doublon = mêmes numéros de série de disques seulement, comptage et libellés en disques ; le PDF groupé affiche le banc comme machine unique et une ligne par disque) ; les journaux de session et le rapport vont dans `lots/<id>/sessions/`. **Non retenu** : un bouton « Éteindre ce PC » dans SecMet ; l'extinction se fait par le menu du bureau de la clé.


États : **aucun lot** → **ouvert** → **clôturé** (archivé, lecture seule), ou **abandonné** quand aucun disque n'a été effacé : sans certificat il n'y a rien à grouper ni à signer, le bouton Clôturer propose alors « Abandonner le lot » (réalisé 2026-11-05). L'abandon est journalisé (`lot_abandoned`, avec le nombre d'entrées en échec ou interrompues), le lot passe dans `archive/` tel quel, avec son journal mais sans certificat groupé ni manifeste, et rien n'est copié sur la partition d'export. Dès qu'un certificat est enregistré, seule la clôture reste possible.

1. **Démarrage** : si un lot est ouvert, SecMet affiche « Lot L-20261030-A — opérateur X — 7 machines — ouvert le … » avec **Continuer**, **Clôturer** ou **Nouveau lot** (ce dernier exige d'abord la clôture). Sans lot ouvert, il propose d'en ouvrir un (opérateur, référence client facultative).
2. **Avant l'effacement**, une entrée « en cours » est ajoutée au journal : machine (fabricant, modèle, numéro de série DMI), disques (nom, modèle, numéro de série), version de SecMet.
3. **Après l'effacement**, le certificat et l'attestation du laptop sont écrits, puis l'entrée passe à « terminée » ou « échec » avec l'empreinte SHA-256 de chaque attestation. L'opérateur éteint le laptop depuis le menu du bureau. Le bouton **Générer le PDF** ne régénère pas les certificats d'une machine déjà au lot (il ouvre le dossier) : une régénération écraserait le fichier enregistré et bloquerait la clôture (« empreinte différente du journal du lot »). Pour un lot déjà touché, la clôture vérifie que le fichier actuel est signé par la clé du poste et désigne la même session, puis propose de l'enregistrer à nouveau : événement `certificate_updated` (ancienne et nouvelle empreintes) dans le journal chaîné.
4. **Reprise après incident** : une entrée restée « en cours » (coupure, plantage, clé arrachée) est signalée au démarrage suivant comme **interrompue** ; l'opérateur la refait ou la consigne en échec.
5. **Machine déjà présente** (même série DMI, mêmes disques) : SecMet demande s'il faut **remplacer** l'entrée précédente (par exemple après un échec dû à un disque gelé). L'ancienne entrée reste dans le journal avec le statut « remplacée ».
6. **Clôture** : voir §M.5.

### Écritures fiables

- `journal.ndjson` ne fait que croître : une ligne par événement, écrite puis forcée sur le support (`fsync`) avant de poursuivre.
- Chaque entrée contient l'empreinte SHA-256 de la précédente : supprimer ou modifier une entrée casse la chaîne.
- `lot.json`, les PDF et les attestations sont écrits dans un fichier temporaire, forcés sur le support, puis renommés (et le dossier forcé à son tour) : un fichier est soit absent, soit complet. L'export actuel procède déjà par fichier temporaire et renommage.

## M.5 Clôture et compilation

1. **PDF groupé régénéré** à partir des attestations signées du lot (pas de fusion de PDF) : synthèse, tableau du lot, pages suivantes si nécessaire. Le moteur (`render_with_logo` avec un identifiant de lot) applique la règle d'identité ci-dessous.
2. **Identité de la machine** :
   - une seule machine dans le lot : bloc « machine » de la synthèse, comme pour un certificat isolé ;
   - plusieurs machines : bloc remplacé par « Machines traitées : N », et numéro de série du laptop affiché en deuxième ligne sous le modèle du disque, dans le tableau (le tableau est déjà plein en largeur A4).
   Reprendre la machine de la première attestation, comme le faisait l'ancien format, serait correct sur un banc fixe mais faux sur un lot de laptops.
3. **Manifeste de lot signé** (`<LOT-ID>-manifest.json`) : identifiant du lot, opérateur, dates d'ouverture et de clôture, nombre de machines, liste des certificats (identifiant et empreinte SHA-256 de chaque attestation), empreinte finale du journal. Il est signé avec la clé de la clé USB et vérifié par `secmet-verify --manifest` (signature, clé de confiance, confrontation aux attestations du dossier : manquante, modifiée ou en trop). Le PDF groupé d'un lot clôturé comporte toujours la synthèse de lot, même pour une seule machine. Seuls les certificats listés au manifeste sont copiés sur la partition d'export ; ceux des entrées remplacées restent dans l'archive. Il comble une faiblesse du format actuel : `…-lot.json` est une suite d'attestations indépendantes, dont on peut retirer une sans que cela se voie.
4. **Export** : PDF groupé, manifeste, attestations, certificats individuels et clé publique de signature (`cle-publique-secmet-<key_id>.pub`, depuis la 0.4.1, §M.6) sont recopiés sur la partition d'export `SECMET-EXP`, dans `<LOT-ID>/`, **rangés par type** (depuis la 0.6.2, `secmet-attest::layout`) :

   ```text
   SECMET-EXP/L-20261130-NLHP/
   ├── groupe/        L-20261130-NLHP-lot.pdf              PDF groupé
   ├── certificats/   SEC-20261130-M1RT_5CG1234XYZ.pdf     PDF unique d'une machine, avec la série du portable
   └── preuves/       L-…-manifest.json, L-….json, SEC-…-sda.json, cle-publique-secmet-<key_id>.pub
   ```

   Le PDF d'une machine porte le numéro de série DMI du portable (lot de machines, clé live ; pas sur un poste, où la machine est toujours le banc ; série vide ou d'usine : nom inchangé). Le manifeste et les attestations restent ensemble dans `preuves/` : `secmet-verify --manifest preuves/L-…-manifest.json` vérifie le lot comme avant. Les lots livrés avant ce rangement (tout à plat dans `<LOT-ID>/`) ne sont ni déplacés ni recopiés, et restent lus par SecMet Regroupement, `secmet-verify`, la recopie et le nettoyage. Hors lot, les certificats suivent la même règle : `SECMET-EXP/<SEC-…>/` sur la clé, `groupe/`, `certificats/` et `preuves/` du dossier des certificats sur un poste. L'archive sur la partition de données reste la référence ; l'export n'est qu'une copie, non bloquante (partition absente ou pleine : la clôture aboutit, le message le dit). Rattrapage (réalisé 2026-11-05) : bouton « Réessayer la copie » dans le compte rendu de clôture, et dans les Réglages de la clé « Recopier les lots clôturés sur la partition d'export », qui recopie depuis `archive/` les lots dont le manifeste manque dans l'export (`lot::export_archived`). **Nettoyage de la clé** (réalisé 2026-11-05, Réglages de la clé seulement, `src/key_cleanup.rs`) : trois groupes à cocher, lots archivés, livrables de l'export (dossiers `L-…` et `SEC-…` seulement), certificats hors lot avec rapports et journaux de session ; inventaire affiché avec les comptes et la taille, confirmation, refus tant qu'un lot est ouvert, refus du groupe « lots archivés » tant qu'un lot clôturé n'a pas sa copie sur l'export (blocage strict décidé le 2026-11-06 : l'archive est alors la seule copie signée, il faut d'abord la recopier ou décocher le groupe) ; `config/`, `app/`, `vault/` et `logs/system` ne sont jamais touchés ; chaque nettoyage est noté dans `logs/cleanup.log`. **Sans lot** sur la clé (réalisé 2026-11-05) : le certificat produit par « Générer le PDF » est copié dans `SECMET-EXP/<SESSION-ID>/` (PDF et attestations JSON) au moment de sa création, pour qu'aucun certificat ne reste enfermé sur la partition ext4. Sur un poste installé, rien n'est jamais copié vers une clé SecMet branchée.
5. **Archivage** : le lot passe dans `archive/` en lecture seule. Le client archive le manifeste de son côté (§M.6).

## M.6 Clé de signature et confiance

- **Principe** (inchangé) : chaque attestation est signée Ed25519 avec la clé privée du poste ; `secmet-verify` contrôle la signature et n'accepte que les **clés publiques de confiance** (`--trust`, `/etc/secmet/trusted-keys`…). Une signature valide prouve seulement que le document vient du détenteur de la clé.
- **Sur une clé live sans persistance**, une nouvelle clé serait créée à chaque démarrage : chaque laptop serait signé par une clé différente et inconnue. Avec `SECMET-DATA`, chaque clé USB a **sa** clé, stable, enregistrée une fois chez le client. Elle est créée par `secmet-make-key.sh` (clé fabriquée depuis le dépôt ou le livrable `.tar`) ou au premier démarrage par `secmet-first-boot` (clé écrite depuis l'image `.img.xz` publiée, qui n'en contient aucune : deux clés écrites depuis la même image n'ont jamais la même identité).
- **Jamais de recréation silencieuse (0.4.1)** : l'application ne crée jamais de clé de signature sur la clé USB. Si `attestation-key.hex` manque (clé perdue : la `.pub` ou `key-history.json` reste ; ou clé jamais créée), aucun certificat n'est signé et le dialogue « Clé de signature absente » s'ouvre au lancement et avant « Générer le PDF » : il rappelle l'ancien `key_id` et ne crée une nouvelle clé que si l'opérateur le demande, en prévenant que le nouvel identifiant est à communiquer aux clients (inscription dans `trusted-keys`, retrait de l'ancien). La création est notée dans `config/key-history.json`. Sur un poste installé, seule la toute première clé (aucune `.pub`) est créée au premier certificat ; une clé perdue y ouvre le même dialogue. `secmet-first-boot` n'a pas changé (il crée encore la clé au démarrage quand `attestation-key.hex` manque ; à revoir avec la reconstruction de l'image).
- **Risque** : la clé privée voyage sur la clé USB, dans un fichier non chiffré (`config/attestation-key.hex`, `0600`). Clé USB perdue, volée ou simplement copiée = possibilité de signer de faux certificats qui passent la vérification, éventuellement antidatés (les dates sont déclarées par le signataire). Une copie ne laisse aucune trace sur la clé.
- **Inscrire la clé chez le client** (0.4.1) : la clé publique et son identifiant (`key_id`, imprimé sur chaque certificat) s'affichent dans les Réglages, section **Clé de signature des certificats** (lecture seule, bouton **Copier** ; rien n'est créé si la clé n'existe pas encore). À chaque clôture, un fichier `cle-publique-secmet-<key_id>.pub`, de même contenu que `config/attestation-key.pub` (la clé en hexadécimal), est joint aux livrables : dans `SECMET-EXP/<LOT-ID>/` sur la clé, dans l'archive du lot sur un poste en mode lot. Le client ajoute cette ligne à sa liste de confiance (`/etc/secmet/trusted-keys`, ou `~/.config/secmet/trusted-keys`, une clé par ligne, `#` pour un commentaire), par exemple `cat cle-publique-secmet-<key_id>.pub | sudo tee -a /etc/secmet/trusted-keys` ; `secmet-verify` l'accepte ensuite sans `--trust`. Pour la **retirer** (clé USB perdue, volée, réécrite avec l'image publiée, qui crée une nouvelle identité), il supprime la ligne. Aucune autorité centrale : la confiance appartient au client.
- **Parades v1** :
  - le client **archive le manifeste signé** de chaque lot clôturé ;
  - en cas de perte, la clé publique est retirée des listes de confiance ; seuls les certificats présents dans un manifeste archivé avant la perte restent crédibles.
- **Évolution** : chiffrement de la clé privée par une phrase de passe saisie à l'ouverture du lot (un code PIN court se casse hors ligne).

## M.7 Horloge (réalisé)

Les laptops de récupération ont souvent une pile de BIOS épuisée (date en 2000) ou une horloge réglée en heure locale par Windows, lue comme UTC par Linux (décalage d'une à deux heures). Les dates des certificats et l'ordre du lot en dépendent.

- `src/clock.rs` est la seule source d'heure de l'application (certificats, lots, journaux). Le contrôle ne tourne qu'en mode clé.
- Horloge synchronisée par le réseau (`systemd-timesyncd`) : acceptée.
- Sinon, la date doit être postérieure aux références connues : construction du logiciel (date de l'exécutable), dernière entrée du lot ouvert, dernier lot clôturé sur la clé. Une date antérieure ouvre un dialogue : **Garder l'horloge du poste** ou **Utiliser cette date** (saisie `AAAA-MM-JJ HH:MM`, appliquée par décalage dans SecMet, sans modifier l'horloge du système).
- Le certificat porte une réserve selon le cas : horloge non synchronisée (aucune source réseau), horloge douteuse conservée sur confirmation, ou date saisie par l'opérateur.
- Le décalage en heure locale/UTC (Windows) n'est pas détectable sans réseau : il reste couvert par la réserve « non synchronisée ».

## M.8 Adaptations de l'interface en mode clé live

- Détection du mode clé live (présence de `SECMET-DATA`).
- Le bandeau « Disque système non identifié » est remplacé par le bandeau du lot, pour ne pas habituer les opérateurs à ignorer un avertissement. Depuis la 0.6.8 (recette 0.6.6, réserve 6), la partition système montée sur `/run/live/medium` fait de la clé le disque système : la racine est identifiée, ni bandeau ni réserve « disque système de l'hôte non identifié » sur les certificats ; ils restent pour une clé copiée en mémoire (`toram`) ou un démarrage réseau.
- « Machine et équipement du banc » devient « Machine » sur les certificats.
- Dialogue de lot au démarrage ; pas de bouton « Éteindre ce PC » (extinction par le menu du bureau).
- Mises à jour : annoncées par le point jaune ; depuis la 0.4.1, le bouton **Installer la mise à jour** n'est proposé ni pendant une opération ni tant qu'un lot est ouvert (raison affichée, bouton **Clôturer le lot…**) : la nouvelle version n'entre qu'après la clôture du lot ([Annexe N](Annexe_N_mises_a_jour.md), §N.1). Depuis la 0.5.0, le déploiement au démarrage (`secmet-app-update`) applique la même garde : une version du magasin `app/` n'est pas déployée tant qu'un lot ouvert l'a été sous une autre version (le lot garde la sienne, message au journal, déploiement au démarrage qui suit la clôture ; §N.6).
- La clé USB reste protégée comme aujourd'hui : ses partitions sont montées, donc INDISPONIBLE.
- Partitions de la clé démarrée (audit du 2026-12-01 ; 0.6.5) : fstab monte `SECMET-DATA` et `SECMET-EXP` par étiquette ; avec deux clés SecMet branchées au démarrage, udev en choisissait une au hasard, et lots, journaux et livrables pouvaient partir sur l'autre clé (au premier démarrage, `secmet-first-boot` pouvait même agrandir son export). Le service `secmet-key-mounts`, après ces montages et avant tout ce qui écrit dessus, garde seulement les partitions du disque qui porte le système démarré (`/run/live/medium`) : un montage venu d'un autre disque est démonté et remplacé par la partition de la clé démarrée ; démarrage en mémoire (`toram`), disque inconnu : l'étiquette doit être unique, sinon rien n'est monté. `secmet-first-boot` prend la partition d'export du disque des données, SecMet n'envoie ses livrables qu'à l'export de ce même disque (`lot::export_mount_on_key`), et le veilleur de la clé, après une veille, ne remonte l'export que s'il est sur le disque des données. Essai QEMU avec deux clés identiques (mêmes étiquettes et PARTUUID), dans les deux ordres sur le bus USB : fstab avait monté les partitions de l'autre clé, `secmet-key-mounts` les a remplacées, journaux écrits sur la seule clé démarrée. Doublures : `packaging/live/tests/key-mounts.sh`.
- `lot.json` (audit du 2026-12-01 ; 0.6.5) : l'identifiant du lot et les noms de fichiers des certificats servent à former des chemins (archive, export) ; au chargement, un identifiant qui n'a pas la forme `L-AAAAMMJJ-XXXX` ou qui n'est pas celui du dossier, ou un nom de certificat qui n'est pas un simple nom de fichier, fait refuser le lot.
- Droits de l'opérateur sur les disques (audit du 2026-12-01, point 10 ; 0.6.4) : la règle PolicyKit de la clé (`49-secmet-live.rules`) ne laisse passer sans mot de passe que monter, déverrouiller, éjecter et mettre hors tension un support **amovible** (`udisks2` : `filesystem-mount`, `encrypted-unlock`, `eject-media`, `power-off-drive`), plus le réseau et l'extinction. Jusqu'à la 0.6.3, elle accordait toutes les actions udisks2 : un programme de la session pouvait, sans mot de passe et hors de SecMet (donc sans trace dans le lot), ouvrir en écriture, formater, repartitionner ou effacer par Secure Erase/Sanitize le disque interne. Ces actions demandent maintenant le mot de passe de la clé, comme le helper de SecMet, qui n'utilise pas udisks. Vérifié avec polkitd sur le banc (`pkcheck`) : ancienne règle, `open-device-system`, `ata-secure-erase` et `nvme-sanitize` accordés ; nouvelle règle, authentification exigée. La partition `SECMET-DATA` est montée par `fstab` au démarrage, hors udisks.
- Bureau de la clé (réalisé) : XFCE sombre et plat (Arc-Dark, icônes elementary-xfce, police Cantarell, menu Whisker avec recherche, barre translucide masquée en permanence (sort au bord haut de l'écran), fond SecMet, démarrage Plymouth sans messages ; ≈ 30 Mo de paquets), fenêtre SecMet maximisée, dialogue des réglages qui défile selon la hauteur de l'écran. Rien n'interrompt un effacement : pas d'extinction d'écran ni de veille d'inactivité, capot fermé ignoré (logind et gestionnaire d'énergie XFCE), pas de verrouillage au réveil.
- Dégel SATA, bouton **Dégeler** (réalisé) : la mise en veille passe par logind (`systemctl suspend`) pour que la session soit prévenue et rallume l'écran au réveil ; un crochet `system-sleep` force en plus DPMS et `xrandr --auto`. La ligne noyau ne porte jamais `nomodeset` (ni `nomodeset=0`, que le noyau lit comme `nomodeset`) : tous les pilotes graphiques seraient désactivés et l'écran ne se rallumerait pas après la veille. La racine reste sur la clé pendant la veille ; la copie du système en mémoire (`toram`) reste disponible comme deuxième entrée du menu (clé retirable après l'ouverture de session, 4 Go de RAM). Pour le diagnostic, le journal système est recopié en texte sur la partition de données (`logs/system/<boot-id>.log`) toutes les minutes, avant une veille et à l'extinction (un journal persistant écrit directement sur la clé bloquait l'extinction).

### Un seul logiciel, deux modes (réalisé)

Il n'existe pas de « version clé » et de « version poste » : le même code et le même paquet `.deb` servent aux deux, et la version déposée dans `app/<version>` sur la clé est celle installée par `apt` sur un banc. Ce qui change est décidé au lancement par la variable `SECMET_DATA_DIR`, que le lanceur `secmet-live` de l'image renseigne (`/media/secmet-data`) et qu'un poste n'a pas. Dans le code, `paths::dedicated_data_dir()` répond vrai sur la clé, et c'est ce test seul qui active ce qui n'a de sens que là :

- la section **Nettoyage de la clé** et le bouton **Recopier les lots clôturés sur la partition d'export** dans les Réglages ;
- les lots obligatoires au démarrage (sur un poste, ils restent optionnels, activés par le réglage `lots_enabled`) ;
- la copie des certificats et des lots sur la partition d'export `SECMET-EXP` ;
- le dépôt des mises à jour téléchargées dans `app/<version>`, en plus de leur installation pour la session en cours.

Sur un poste, lancé sans la variable, les données vont dans `~/.config/secmet` et `~/.secmet_logs`, il n'y a pas de partition d'export, et le nettoyage n'est pas proposé : il n'y a pas de clé à nettoyer, et effacer `~/.secmet_logs` reviendrait à supprimer les archives du poste sans copie ailleurs. Pour tester l'interface de la clé sur un banc, il suffit de lancer le binaire installé avec `SECMET_DATA_DIR` pointé sur la partition de données de la clé montée.

Les mises à jour suivent deux chemins pour une même release ([Annexe N](Annexe_N_mises_a_jour.md)). Le bouton **Installer la mise à jour** télécharge le paquet et vérifie sa signature dans les deux cas, puis l'installe par `apt-get` ou `dnf` sous `pkexec` (mot de passe du compte) ; **Relancer SecMet** démarre la nouvelle version. Sur un poste, l'installation est durable. Sur la clé, dont le système vit en mémoire et repart de l'image à chaque démarrage, l'installation ne vaut que pour la session : le paquet vérifié est donc aussi déposé dans `app/<version>`, et le service `secmet-app-update` le redéploie à chaque démarrage en gardant la version précédente en repli ([Annexe N](Annexe_N_mises_a_jour.md), §N.6). L'image de la clé embarque toujours la version avec laquelle elle a été fabriquée ; elle ne sert plus que de base, `app/` fait la version courante. Clé et banc se mettent donc à jour indépendamment et peuvent différer d'une version sans conséquence, les données de la clé restant lisibles par toute version depuis la 0.3.9.

## M.9 Contraintes matérielles

| Situation | Conséquence | Repli |
|-----------|-------------|-------|
| Secure Boot actif | Démarre avec le chargeur (shim 16.1, signé par les autorités Microsoft 2011 et 2023) et le noyau signés de Debian ; SecMet n'ajoute aucun module noyau | PC « Secured-core » : activer dans le BIOS l'autorité Microsoft tierce (« Allow Microsoft 3rd party UEFI CA ») |
| BIOS protégé par mot de passe, démarrage USB désactivé | La clé ne démarre pas | Démonter le disque et le traiter au banc |
| Mode Intel RST / « RAID On » | Le NVMe peut être invisible | Passer en AHCI dans le BIOS, ou banc |
| SSD SATA gelé (fréquent sur laptop) | SANITIZE et SECURITY ERASE refusés | Dégel (bouton **Dégeler**) par mise en veille (logind) ; la sortie de veille varie selon les modèles : si l'écran reste noir, forcer l'extinction et relancer (le lot est conservé) ; à défaut, écriture hôte ou banc |
| Veille qui coupe l'USB (constaté sur HP EliteBook Folio 1020 G1) | La clé revient sous un autre nom au réveil (`sdb` → `sdc`) : système de la clé, données et export décrochés | Rebranchement automatique (0.5.0-rc4) par un veilleur résident en mémoire : le système live est rebranché sur la clé revenue (`LOOP_CHANGE_FD`), données et export remontés après contrôle de leur PARTUUID, en quelques secondes après le réveil ; cliquer ensuite sur **Rafraîchir** ; si le rebranchement échoue, SecMet le dit (« la clé SecMet a été déconnectée (veille)… : redémarrez sur la clé ») au lieu de marquer les disques comme utilisés par le système |
| Matériel très récent | Pilotes absents d'un noyau ancien | Noyau 6.12 de Debian 13, mis à jour par les versions intermédiaires de trixie ; image reconstruite périodiquement |
| Wi-Fi Broadcom ancien (BCM4312, BCM4313, BCM43142, BCM4352… ; constaté sur HP ProBook 455 G3) | Aucun réseau Wi-Fi dans le menu réseau : la puce n'a pas de pilote libre, seulement le pilote propriétaire `wl` (`broadcom-sta`, section non-free de Debian), volontairement absent de la clé (module compilé non redistribuable tel quel, refusé par Secure Boot faute de signature) | Câble Ethernet, partage de connexion USB d'un téléphone, ou clé Wi-Fi USB à puce prise en charge (MediaTek MT7601U ou MT7612U, Realtek RTL8188, Atheros AR9271) : ses réseaux apparaissent dans le menu réseau de la barre du haut (Réseaux disponibles, puis mot de passe) |

## M.10 Hors périmètre v1

- Plusieurs clés USB sur un même lot (lot partagé entre clés). Le regroupement après coup des lots de plusieurs clés est réalisé : §M.12.
- Phrase de passe sur la clé de signature.
- Synchronisation réseau des lots ou des certificats.

## M.11 Recette

Scénarios de recette de la clé et des lots ; ils sont repris et complétés dans l'[Annexe C](Annexe_C_plan_de_recette.md), §C.3 (R-24 à R-40), qui fait référence :

| Scénario | Résultat attendu |
|----------|------------------|
| Démarrage de la clé sur 4 à 5 modèles de laptops, Secure Boot actif | SecMet s'ouvre, disque interne listé, clé USB INDISPONIBLE |
| Lot de 3 laptops, extinction entre chaque | Au démarrage, proposition de continuer le lot ; 3 entrées terminées |
| Coupure d'alimentation pendant un effacement | Entrée signalée interrompue au démarrage suivant ; lot intact |
| Horloge du BIOS en 2000 | Date refusée, confirmation demandée, réserve sur le certificat |
| Même laptop traité deux fois | Proposition de remplacer l'entrée ; ancienne entrée « remplacée » |
| Clôture | PDF groupé avec « Machines traitées : 3 » et séries par ligne ; manifeste valide avec `secmet-verify` |
| Attestation retirée du lot après clôture | Manifeste en désaccord, détecté par `secmet-verify` |
| Clé branchée sur un PC Windows | Partition d'export lisible ; proposition de formatage refusée par **Annuler**, clé intacte ensuite |

## M.12 Regroupement des lots de plusieurs clés (réalisé 2026-11-27, phase 1)

**Besoin.** Pour aller plus vite, un atelier traite une même mission avec plusieurs clés (par exemple 100 portables avec 5 clés, un lot ouvert sur chacune). Le client veut un seul livrable, pas cinq PDF.

**Outil.** **SecMet Regroupement** (`secmet-consolidate`, crate `crates/secmet-consolidate`, egui) est un outil séparé, pour Linux (AppImage) et Windows (`.exe`), comme SecMet Clé USB ; le cœur est dans `secmet_attest::consolidation` et le PDF dans `secmet_attest::pdf::grouped`. On lui donne les dossiers des lots clôturés (`SECMET-EXP/<LOT-ID>/`) ou la partition `SECMET-EXP` d'une clé entière (ses lots sont pris, les dossiers de certificats hors lot ignorés). Ligne de commande : `secmet-consolidate --out <dossier> [--lang fr|en|de] <lot ou partition>...`.

**Contrôles, lot par lot** (un lot refusé l'est avec sa raison) :
- lot clôturé seulement : sans manifeste (lot ouvert, dossier quelconque), refus ;
- signature du manifeste, signature de chaque attestation, même clé pour le manifeste et ses attestations ;
- confrontation au manifeste (`manifest::reconcile`) : aucune attestation manquante, modifiée ou en trop ;
- la clé publique jointe (`cle-publique-secmet-….pub`) est celle qui a signé le lot ;
- (0.6.3) aucun lien symbolique ni jonction dans le lot (refus) ; seuls les fichiers ordinaires de la racine et de `groupe/`, `certificats/`, `preuves/` sont recopiés ; taille des fichiers et des JSON plafonnée.

**Clés de confiance (0.6.3).** Une signature valide prouve seulement que le lot vient du détenteur de sa clé. Le regroupement confronte donc chaque clé à la liste de confiance du poste, la même que `secmet-verify` (`/etc/secmet/trusted-keys`, `~/.config/secmet/trusted-keys`, sous Windows `%APPDATA%\secmet\trusted-keys`) : une clé absente, ou l'absence de liste, s'affiche **en rouge** dans la fenêtre et dans le PDF (« clé de signature … inconnue »), sans bloquer le regroupement.

**PDF recopiés, non signés (0.6.5, audit du 2026-12-01).** Le manifeste signé d'un lot fixe l'empreinte de chaque attestation JSON, pas celle des PDF (`groupe/`, `certificats/`). Le regroupement recopie les PDF tels quels, mais ne les présente plus comme des preuves : ils sont absents du tableau des empreintes de la synthèse, dont le texte précise que ce sont des copies de lecture non garanties ; dans l'index JSON, chaque fichier porte `"signed"` (vrai pour le manifeste, les attestations et la clé publique vérifiés, faux pour les PDF et tout autre fichier). Un PDF modifié après coup ne fait pas refuser le lot : rien ne le couvre, seuls les certificats JSON signés font foi.

**Règles de regroupement** (décidées le 2026-11-27) :
- un même lot ajouté deux fois (même clé, même identifiant, même signature) n'est compté qu'une fois ; deux copies divergentes sont refusées ; un même certificat dans deux lots est refusé ;
- **disque repassé** sur une autre clé (même modèle, même numéro de série et même machine dans plusieurs lots) : le dernier effacement **réussi** compte, à défaut le dernier passage ; les autres certificats sont listés comme « repassé (remplacé par … ) » et ne sont pas comptés. Depuis la 0.6.3, la machine (série DMI) fait partie de l'identité : deux portables dont les disques annoncent la même série ne sont pas un repassage ; un échec remplacé par un succès est toujours signalé, avec la clé quand elle change. Un disque sans numéro de série exploitable (vide, valeur d'usine, un seul caractère répété) ne peut pas être rapproché (avertissement) ;
- les lots sont reliés par la **référence client** déjà signée dans le manifeste : références différentes, ou absentes sur plusieurs lots, donnent un avertissement, pas un refus. Pas d'identifiant de mission, pas de changement de format du manifeste ;
- politiques de classement différentes selon les lots : avertissement.

**Livrable.** Un dossier `R-<AAAAMMJJ>-<code>` (le code est une empreinte des manifestes regroupés : le même jeu de lots donne le même nom, et un regroupement existant n'est jamais écrasé). Il est construit sous un nom temporaire puis renommé : complet ou absent.
- `sources/<key_id>/<LOT-ID>/` : tous les fichiers de chaque lot, **recopiés tels quels**, empreinte contrôlée après copie ; chaque lot y reste vérifiable par `secmet-verify --manifest` ;
- `R-….json` : index non signé (lots, empreinte de chaque fichier recopié, certificats et statut compté ou repassé, avertissements) ;
- `R-….pdf` : synthèse de quelques pages (9 pour 100 portables sur 5 clés), en français, anglais ou allemand : bilan (machines, disques uniques, réussis, échecs, repassés, à détruire), référence, période, opérateurs, tableau des lots (clé, opérateur, clôture), **liste des machines** triée par numéro de série (série, constructeur et modèle, disques, résultat, lot), à comparer à l'inventaire pour repérer un portable oublié, une ligne par disque (n° de machine, modèle, série, taille, méthode, résultat, lot, certificat), empreintes des manifestes et des clés publiques (les preuves vérifiées). La machine est celle signée dans chaque attestation (`bench` : constructeur, modèle, série DMI) ; un portable repassé sur une autre clé reste une seule machine ; une série d'usine (vide, « To Be Filled By O.E.M. », « Default string »…) n'identifie rien et la machine est alors « non renseignée », une par session. L'index JSON reprend la série et le modèle de la machine de chaque certificat. Le détail par disque reste dans les PDF et attestations d'origine.

**Pas de signature (phase 1).** Le regroupement ne ré-atteste rien : la synthèse le dit sur chaque page, et la preuve reste celle des lots (manifestes et attestations signés par chaque clé). Une signature de l'index garantirait en plus qu'aucun lot n'a été retiré du regroupement ; elle est à décider avec le client, et ajoutable sans casser ce format.

**Limite connue.** Rien de signé n'indique si un lot a été fait sur une clé live ou sur un poste installé : le regroupement ne peut pas refuser le mélange des deux.

---

## Documents connexes

| Document | Objet |
|----------|-------|
| [Annexe N — Mises à jour et publication](Annexe_N_mises_a_jour.md) | Versions sur la clé, mise à jour du système de la clé |
| [Annexe H — Déploiement du banc](Annexe_H_deploiement_banc.md) | Modes de déploiement actuels (dédié, live USB, PXE, AppImage) |
| [Annexe F — Spécification technique](Annexe_F_specification_technique.md) | Architecture actuelle (attestation, PDF, helper) |
