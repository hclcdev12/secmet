# Fiche de recette — SecMet 0.6.6

Procès-verbal de recette de SecMet 0.6.6 au regard du plan de recette ([Annexe C](../Annexes/Annexe_C_plan_de_recette.md)), lui-même issu du cahier des charges « SEC-Met » du 17/07/2026.

| | |
|---|---|
| Version recettée | SecMet 0.6.6 (tag `v0.6.6`, commit `f9cb55d`), release signée du 2026-12-07, clé de version `7854d9fe5a5e2be6` |
| Livrables | <https://github.com/hclcdev12/secmet/releases/tag/v0.6.6> : paquets `.deb` et `.rpm`, AppImage, image de la clé USB, SecMet Clé USB et SecMet Regroupement (Linux, Windows) |
| Ouverture de la recette | 2026-12-07 |
| Clôture de la recette | — |

## Comment lire cette fiche

Chaque scénario de l'Annexe C est rejoué sur la version 0.6.6 et reçoit un résultat.

- **Contrôle automatique** : tests rejoués sans matériel à chaque version, par l'intégration continue (CI) ou la chaîne de publication. Ils valident la logique ; l'essai réel valide le parcours de l'opérateur.
- **Essai réel**, selon qui le joue :
  - **Banc** : poste d'essai installé (Linux Mint 22.2, disques SATA Toshiba MK1655GSX 160 Go, Hitachi HTS723232A7A364 320 Go, SSD SK hynix SC210 128 Go) ;
  - **QEMU** : clé USB SecMet virtuelle écrite depuis l'image publiée, démarrée dans une machine virtuelle (UEFI ou BIOS) ;
  - **VM Windows** : Windows 11 en machine virtuelle ;
  - **Matériel** : portables et disques réels, joué par l'opérateur.
- **Résultat** : ✅ conforme · ⚠️ conforme avec réserve · ❌ non conforme · ⏳ à jouer · — sans objet.
- Un scénario **indispensable** non conforme bloque la livraison (Annexe C §C.6).

### Preuves automatiques de la 0.6.6

| Preuve | Contenu | Résultat |
|---|---|---|
| CI, run [47804544135](https://github.com/hclcdev12/secmet/actions/runs/47804544135) (`f9cb55d`) | fmt, clippy strict, tests du workspace (423), scripts de démarrage de la clé avec doublures, documentation installée, shellcheck, `cargo audit`, licences | ✅ |
| Publication, run [47804543837](https://github.com/hclcdev12/secmet/actions/runs/47804543837) (`v0.6.6`) | construction de tous les livrables, installation seule des `.deb` dans `debian:12` et `debian:13`, signature de `SHA256SUMS`, publication | ✅ |
| Vérification de la release publiée (2026-12-07) | `secmet-release verify --trust <clé de version>` sur les 14 livrables, avec l'outil 0.6.6 et avec l'outil 0.6.5 | ✅ 14/14 |

## C.1 Scénarios indispensables

| N° | Scénario | Contrôle automatique | Essai réel | Résultat | Date | Preuve, remarques |
|---|---|---|---|---|---|---|
| R-01 | Installation du `.deb` sur un poste vierge | `.deb` installés dans `debian:12` et `debian:13` (publication) | Banc | ✅ | 2026-12-07 | QEMU, même poste après R-18 : `apt-get install ./secmet_0.6.7.ubuntu24.04_amd64.deb` (Debian 13) → `pkexec` setuid, policy, entrée de menu `secmet.desktop` (Système), TestDisk recommandé installé ; lancement par l'entrée de menu (`exo-open`) sans erreur, inventaire. Poste non vierge au sens strict (système de la clé) ; installation sur conteneurs `debian:12` et `debian:13` vierges : CI de publication |
| R-02 | Effacement d'un HDD USB par écriture hôte | — | Banc | ✅ | 2026-12-07 | QEMU : disque USB 1,1 Go, écriture hôte (NIST Clear, 1 passe + zéros), relecture 1002 blocs, 0 anomalie ; le banc n'a pas de disque USB |
| R-03 | Effacement d'un SSD SATA interne (firmware) | — | Banc (SK hynix) | ✅ | 2026-12-07 | Banc : SK hynix SC210, ATA Security Erase enhanced, relecture OK, certificat `SEC-20261207-6WKI-sdc` |
| R-04 | Effacement du disque système refusé | filtre des disques (tests) | Banc | ✅ | 2026-12-07 | QEMU : la clé de démarrage est listée INDISPONIBLE « utilisé par le système (monté) » ; le banc démarre en réseau, sans disque système |
| R-05 | Deux disques en parallèle | — | Banc | ✅ | 2026-12-07 | Banc : sda (Security Erase, 57 min) et sdb (Security Erase enhanced) en parallèle, plus sdc ; QEMU : sda et disque USB en parallèle |
| R-06 | Arrêt d'un effacement par écriture hôte | — | Banc | ✅ | 2026-12-07 | QEMU : arrêt à mi-parcours → ARRÊTÉ, « Vérification : non effectuée (interrompu) », entrée du lot en échec |
| R-07a | Certificat PDF individuel | rendu PDF et attestations (tests) | Banc | ✅ | 2026-12-07 | Banc : `SEC-20261207-6WKI.pdf` (synthèse + une page par disque, QR), JSON signés vérifiés par `secmet-verify` |
| R-07b | Certificat PDF groupé (lot) | lot, manifeste (tests) | Banc | ⚠️ | 2026-12-07 | QEMU : lot `L-20261207-UWDY`, PDF de 5 pages (4 disques, 3 machines) ; banc, mode lot : `L-20261207-TYOI` (allemand), manifeste vérifié ; réserve 5 |
| R-08 | Migration de `~/.shred_graphique_logs/` | — | Banc | ✅ | 2026-12-07 | Banc, 0.6.7, cas « fusion » (`~/.secmet_logs` existant) : ancien dossier préparé (session, rapport JSON, PDF) ; au lancement « Migration des logs : OK », données sous `~/.secmet_logs`, chemins et noms réécrits dans le JSON, ancien dossier sauvegardé en `~/.shred_graphique_logs.bak`. Cas « renommage » couvert par les tests. Fichiers de test retirés ensuite |
| R-09 | Logo dans l'application et le PDF | — | Banc | ✅ | 2026-12-07 | Logo SecMet dans la fenêtre et en tête de chaque page du PDF (banc et clé) |
| R-10 | PDF d'un sous-ensemble de disques | — | Banc | ✅ | 2026-12-07 | Banc : PDF de sda et sdc seulement, sdb décoché |
| R-11 | Vérification par relecture | — | Banc | ✅ | 2026-12-07 | Banc et QEMU : relecture de 1002 à 1003 blocs, 0 anomalie, aucune signature résiduelle, sur chaque disque |
| R-12 | Lancement sans bit setuid sur `pkexec` | — | Banc | ⚠️ | 2026-12-07 | QEMU, `.deb` 0.6.7, `chmod u-s /usr/bin/pkexec` : SecMet refuse de démarrer, mais le message (« pkexec … n'a pas le bit setuid root requis », correctifs `make fix-pkexec`, `chmod u+s`) ne va que sur la sortie d'erreur : lancé depuis le menu, l'application se ferme sans rien afficher (réserve 11). Bit remis ensuite |
| R-17 | `secmet-verify` hors ligne | signature, clé inconnue, altération (tests) | Banc | ✅ | 2026-12-07 | Certificat réel du banc : clé inconnue → code 1, `--trust` clé ou key_id → 0, numéro de série modifié → INVALIDE |

## C.2 Scénarios souhaitables

| N° | Scénario | Contrôle automatique | Essai réel | Résultat | Date | Preuve, remarques |
|---|---|---|---|---|---|---|
| R-13 | Dégeler un SSD SATA (mise en veille) | — | Matériel (portable) | ⏳ | | |
| R-04b | `ExecutePlan` direct au helper, disque système | refus `HostsSystem` (tests du helper) | Banc | ✅ | 2026-12-07 | QEMU, client de test parlant directement au helper 0.6.7 (`Authenticate`, `ScanDevice`, `ExecutePlan`) sur la clé elle-même (`/dev/sdb`, système) : verdict « refused (Mounted) », `ExecutePlan` avec l'identité exacte refusé « périphérique occupé : O_EXCL refusé », aucune écriture. `HostsSystem` non posé sur média live (même cause que la réserve 6) : la protection passe par le montage et le verrou exclusif |
| R-14 | SSD USB : écriture hôte, réserve « pont USB » | — | Matériel (SSD USB) | ⏳ | | |
| R-15 | Poste sans `hdparm`, `nvme-cli`, `smartmontools` | accès natifs (tests) | QEMU (clé) | ✅ | 2026-12-07 | Banc, 0.6.7, `hdparm` et `smartctl` retirés temporairement (`nvme-cli` absent) : inventaire, fenêtre SMART complète (attributs, santé 96 %), effacement ATA Security Erase enhanced du SSD (1003 blocs relus, 0 anomalie). La clé USB ne contient aucun des trois outils (liste des paquets de l'image). NVMe : pas de disque NVMe au banc |
| R-16 | Validation TestDisk | — | Banc | ✅ | 2026-12-07 | QEMU : sda et disque USB ; banc : SSD SK hynix ; « aucune partition ou structure récupérable » après effacement |
| R-18 | Premier lancement de l'AppImage sans composant | — | QEMU (poste vierge) | ✅ | 2026-12-07 | QEMU, clé (Debian 13) dont `secmet` et `testdisk` ont été retirés, AppImage 0.6.7 publiée : dialogue « Installation de SecMet » (première utilisation, composant système), un mot de passe, helper + policy + TestDisk embarqué (`/usr/lib/secmet/`) installés, inventaire affiché, TestDisk actif ; second lancement : plus de dialogue d'installation, seule l'autorisation habituelle |
| R-19 | Réglages : langue, logo, opérateur | — | Banc | ⚠️ | 2026-12-07 | Banc : langue (français, anglais, allemand) et opérateur pré-rempli repris dans les dialogues et le PDF ; logo personnalisé non rejoué ; réserve 8 |
| R-20 | Disque ATA verrouillé, mot de passe connu | — | Matériel (disque verrouillé) | ⏳ | | |
| R-21 | SECURITY ERASE interrompu : mot de passe levé | coffre (tests) | Matériel | ⏳ | | |
| R-23 | Mises à jour : hors ligne, annonce, `latest.json` altéré | annonces signées, clé inconnue (tests) | Banc | ✅ | 2026-12-07 | Banc, 0.6.7, canal local (`SECMET_UPDATE_URL`) : hors ligne (port fermé) → démarrage normal, « Vérification impossible : … Connexion refusée » ; `latest.json` altéré (version 9.9.9 sous la signature d'origine) → « signature invalide », aucune annonce ; signé par une clé jetable inconnue → « latest.json signé par une clé inconnue », aucun point jaune. QEMU, clé 0.6.6 sur le canal réel : point jaune, « Nouvelle version disponible : 0.6.7 (2026-12-07) » et notes affichées |
| R-22 | Certificats en anglais et en allemand | — | Banc | ✅ | 2026-12-07 | Banc : certificat anglais (`SecMet erasure certificate`) et allemand (`SecMet-Löschzertifikat`, lot `L-20261207-TYOI`) ; réserve 9 |

## C.3 Clé USB SecMet et lots

| N° | Scénario | Contrôle automatique | Essai réel | Résultat | Date | Preuve, remarques |
|---|---|---|---|---|---|---|
| R-24 | Fabrication de la clé sous Linux | filtre des disques, GPT (tests) | Poste Linux, clés réelles | ⏳ | | |
| R-25 | Fabrication de la clé sous Windows | — | VM Windows, clé réelle | ⏳ | | |
| R-26 | Image altérée ou signée par une autre clé | vérification (tests) | Poste Linux (`--verify`) | ✅ | 2026-12-07 | `secmet-key-writer --verify` : image intacte VALIDE ; un octet changé → empreinte différente ; `SHA256SUMS` re-signé par une autre clé → refusé |
| R-27 | Premier démarrage de la clé | — | QEMU | ✅ | 2026-12-07 | `make live-dist-check` sur l'image publiée, BIOS et UEFI : clé de signature créée, export agrandi à 6 Go, SecMet 0.6.6 déployé, contrôle du système OK ; réserve 7 |
| R-28 | Démarrage sur 4 à 5 portables, UEFI Secure Boot et BIOS | — | Matériel (portables) | ⏳ | | |
| R-29 | Lot de 3 portables | cycle de vie du lot (tests) | QEMU | ✅ | 2026-12-07 | QEMU : 3 machines (numéros de série distincts) avec extinction entre chacune ; « Lot en cours… Continuer » à chaque démarrage |
| R-30 | Coupure d'alimentation pendant un effacement | entrées interrompues (tests) | QEMU, puis matériel | ✅ | 2026-12-07 | QEMU : VM tuée à 37 % ; au redémarrage « 1 machine interrompue : à refaire ou à consigner en échec », refaite ensuite. Matériel : groupe 3 |
| R-31 | Même portable traité deux fois | doublons (tests) | QEMU | ✅ | 2026-12-07 | QEMU : « Machine déjà dans le lot (statut…) » avec Annuler / Ajouter quand même / Remplacer ; les entrées remplacées ne figurent pas au PDF |
| R-32 | Clôture du lot | manifeste signé (tests) | QEMU | ✅ | 2026-12-07 | QEMU : PDF groupé, manifeste signé, archive, copie sur l'export |
| R-33 | Attestation retirée ou modifiée après clôture | confrontation au manifeste (tests) | Poste Linux | ⚠️ | 2026-12-07 | Certificat modifié → « empreinte différente du manifeste » ; retiré → « fichier manquant » ; étranger ajouté → « absent du manifeste » ; manifeste modifié → INVALIDE ; code 1 à chaque fois. Réserve 1 |
| R-34 | Clé branchée sur un PC Windows | — | VM Windows, clé réelle | ⏳ | | |
| R-35 | Horloge du BIOS en 2000 | horloge (tests) | QEMU | ✅ | 2026-12-07 | QEMU : horloge antérieure au lot détectée, date saisie par l'opérateur, réserve « date et heure saisies par l'opérateur » au certificat |
| R-36 | Lot sans disque effacé : abandon | abandon (tests) | QEMU | ✅ | 2026-12-07 | QEMU : « Aucun disque effacé… peut être abandonné » → lot archivé avec son journal, sans certificat |
| R-37 | Clôture, export absent ou plein | recopie des lots (tests) | QEMU | ✅ | 2026-12-07 | QEMU, export absent : lot clôturé et archivé, « Partition d'export absente (SECMET-EXP) : rien n'a été copié ». Export plein : tests seulement |
| R-38 | Nettoyage de la clé | nettoyage (tests) | QEMU | ✅ | 2026-12-07 | QEMU : 2 lots archivés + 1 dossier d'export supprimés (2 Mo), clé de signature conservée |
| R-39 | Poste installé en mode lot | — | Banc | ✅ | 2026-12-07 | Banc (paquet installé, mode lot) : « Ouvrir un lot » au démarrage, référence client, clôture → `groupe/`, `certificats/`, `preuves/` dans `~/Documents/SecMet-Certificats/L-20261207-TYOI`, archive dans `~/.secmet_logs/archive` |
| R-40 | Mot de passe ATA inconnu : à détruire | — | Matériel (disque verrouillé) | ⏳ | | |
| R-48 | SecMet Regroupement, deux clés | regroupement (tests) | Poste Linux, VM Windows | ✅ | 2026-12-07 | Linux, `secmet-consolidate` 0.6.6 (ligne de commande) : lot QEMU (clé `7bdff…`) + lot du banc (clé `ec44…`) → 4 machines, 5 disques ; alerte « aucune clé de confiance enregistrée », avertissement « références client différentes ». VM Windows 11, `secmet-consolidate_0.6.7_x86_64.exe` publié, mêmes deux lots ajoutés par la boîte de sélection de dossier : même bilan et mêmes alertes, 4 machines listées par numéro de série ; « Regrouper » → `R-20261207-1E85E8` (PDF 2 pages ouvert dans Edge : 5 sur 5, deux clés, avertissements repris, lots 0.6.6 et 0.6.7) |
| R-49 | SecMet Regroupement, lots refusés | refus (tests) | Poste Linux | ✅ | 2026-12-07 | Certificat altéré → « REFUSÉ … signature invalide », regroupement abandonné, code 1 ; même lot donné deux fois → « compté une seule fois » |
| R-50 | Livrables sur `SECMET-EXP` | export (tests) | QEMU | ✅ | 2026-12-07 | QEMU : `groupe/` (PDF du lot), `certificats/` (un PDF par machine), `preuves/` (JSON, manifeste, clé publique) |

## C.4 Mises à jour

| N° | Scénario | Contrôle automatique | Essai réel | Résultat | Date | Preuve, remarques |
|---|---|---|---|---|---|---|
| R-41 | Vérification automatique décochée | — | Banc | ✅ | 2026-12-07 | Banc, 0.6.7, canal local (`SECMET_UPDATE_URL`) : case décochée, vérification due → aucune requête au lancement (journal du serveur vide), « Jamais vérifié » ; **Vérifier maintenant** → une requête, « Vous utilisez la dernière version » |
| R-42 | Poste : **Installer la mise à jour** | choix et installation du paquet (tests) | Banc (0.6.3 → 0.6.6) | ✅ | 2026-12-07 | Banc : « Nouvelle version disponible : 0.6.6 » → Installer → `apt-get install` via Polkit → Relancer SecMet → 0.6.6 |
| R-43 | Clé : mise à jour puis redémarrage | `make test-live-scripts` (CI) | QEMU | ✅ | 2026-12-07 | QEMU, clé écrite depuis l'image 0.6.5 publiée : pastille « mise à jour », notes de la 0.6.6 affichées, Installer → Polkit → « Version 0.6.6 installée » ; après redémarrage de la clé, « À propos » : 0.6.6 |
| R-44 | `secmet-release verify` | vérification de release (tests) | Poste Linux | ✅ | 2026-12-07 | Release 0.6.6 : 14/14 ; fichier modifié → empreinte différente, code 1 ; autre clé → clé non vérifiée, code 1 |
| R-45 | Lot ouvert : mise à jour bloquée | — | Banc | ✅ | 2026-12-07 | QEMU, clé 0.6.5 avec un lot ouvert : « Lot … ouvert : clôturez-le avant d'installer la mise à jour », bouton « Clôturer le lot… » à la place d'« Installer » ; après abandon du lot, « Installer la mise à jour » apparaît |
| R-46 | Clé publique de signature avec les livrables | — | QEMU, banc | ✅ | 2026-12-07 | QEMU et banc : `cle-publique-secmet-<key_id>.pub` dans `preuves/` avec les livrables de chaque lot |
| R-47 | Intégrité du système de la clé | contrôle d'image (tests) | QEMU | ✅ | 2026-12-07 | QEMU : `grub.cfg` modifié → bandeau rouge au démarrage de SecMet et réserve « système de la clé USB altéré » au certificat |

## Non-conformités et réserves

| N° | Constat | Gravité | Suite |
|---|---|---|---|
| 1 | `secmet-verify --manifest L-…-manifest.json` lancé depuis le dossier du lot (nom de fichier sans chemin) : tous les certificats sont déclarés « fichier manquant », code 1. Avec `./L-…-manifest.json` ou un chemin complet, le résultat est conforme. Le défaut ne fait jamais passer un lot altéré pour conforme. | Moyenne | Corrigée en 0.6.7, vérifiée sur 0.6.7-rc1 le 2026-12-07 (`secmet-verify --manifest <nom nu>` depuis `preuves/` : 4 attestations conformes, code 0 (lot QEMU UWDY)) |
| 2 | Bouton d'alimentation (ACPI) sans effet sur le bureau de la clé ; l'extinction se fait par le menu du bureau. | Mineure | À confirmer sur portable réel (groupe 3) |
| 3 | Console texte de la clé (Ctrl+Alt+F2) en clavier QWERTY, le bureau étant en AZERTY. | Mineure | Corrigée (0.6.8) : le cache clavier des consoles (`/etc/console-setup`) était resté en `us` ; il est recalculé en AZERTY à la construction de l'image (`setupcon --save-only`), qui échoue s'il ne l'est pas. Vérifié dans l'image 0.6.6 (touche 16 = `q`) et dans un conteneur Debian 13 (touche 16 = `a`) ; à revoir sur la clé 0.6.8 |
| 4 | Fenêtre « Certificat PDF créé » : « la version signée… est enregistrée dans le même dossier », alors que les JSON sont dans `preuves/` à côté de `certificats/`. | Mineure | Corrigée en 0.6.7, vérifiée sur 0.6.7-rc1 le 2026-12-07 (banc, FR : « …enregistrée dans : /home/goupil/Documents/SecMet-Certificats/preuves ») |
| 5 | PDF de lot : « Généré le » donne l'heure du premier certificat (12:49) et non celle de la clôture (13:19). | Mineure | Corrigée en 0.6.7, vérifiée sur 0.6.7-rc1 le 2026-12-07 (banc, lot L-20261207-ZPHX : « Généré le 07/12/2026 à 14:38:57 » = closed_at du manifeste (certificat émis à 14:35:56)) |
| 6 | Certificats faits depuis la clé : réserve « disque système de l'hôte non identifié (système démarré sur média live ou ZFS) », alors que la clé est bien reconnue et refusée. La formulation peut inquiéter le client. | Mineure | Corrigée (0.6.8) : sur un système live, le disque qui porte le média (`/run/live/medium`) est le disque système ; la clé est reconnue comme telle, la racine est identifiée, plus de bandeau ni de réserve. Reste pour une clé copiée en mémoire ou un démarrage réseau. Test unitaire ; à revoir sur la clé 0.6.8 |
| 7 | Premier démarrage de la clé : message noyau « sdb3: Can't mount, would change RO state ». Sans effet sur le fonctionnement. | Mineure | Corrigée (0.6.8), et plus grave que prévu : `secmet-first-boot` remontait en lecture seule l'export déjà monté par fstab ; le noyau refusait (le message), et la vérification « export vide » était alors sautée : un export qui avait reçu des fichiers avant le premier démarrage aurait été agrandi et reformaté. Le script lit désormais l'export là où il est monté et ne touche à rien s'il est illisible. Test sur doublures `packaging/live/tests/first-boot.sh` (11 cas ; l'ancien script en échoue 5) ; à revoir sur la clé 0.6.8 |
| 8 | Changer de langue dans les Réglages reconstruit la fenêtre : les disques repassent « inactif » alors que la session d'effacement reste en mémoire. Relancer ensuite un disque déjà certifié réutilise l'identifiant de session : sur le banc, le second effacement du SSD a écrasé le PDF (`SEC-20261207-6WKI.pdf`, qui couvrait sda et sdc) et l'attestation `SEC-20261207-6WKI-sdc.json` du premier ; deux opérations différentes ont porté le même identifiant. « Rafraîchir » demande confirmation et ouvre une nouvelle session ; le changement de langue ne le fait pas. | Moyenne | Corrigée en 0.6.7, vérifiée sur 0.6.7-rc1 le 2026-12-07 (banc : C2EH (FR) → anglais → relance sdc → FDBC ; C2EH inchangé (sha256), deux signatures VALIDE ; relance en lot → 4WQ0) |
| 9 | Interface en anglais : l'état des disques reste « Succès » dans la liste du dialogue PDF. | Mineure | Corrigée en 0.6.7, vérifiée sur 0.6.7-rc1 le 2026-12-07 (banc, EN : « sdc — /dev/sdc (SSD SATA) — Success ») |
| 10 | Métadonnées PDF : `/CreationDate` sans fuseau horaire ; une visionneuse peut l'afficher décalée (pdfinfo : 15:38 CET pour 14:38 locales). Antérieur à 0.6.7, contenu visible correct. | Mineure | Corrigée en 0.6.7 (2999b7f) : `/CreationDate (D:…+01'00')`, test unitaire ; à contrôler sur un PDF de la 0.6.7 publiée |
| 11 | Démarrage sans bit setuid sur `pkexec` (R-12) ou sans `pkexec` : le refus n'est écrit que sur la sortie d'erreur, avec des consignes de développeur (`make fix-pkexec`). Lancé depuis le menu, SecMet se ferme sans fenêtre. | Moyenne | Corrigée (0.6.8) : fenêtre « SecMet ne peut pas démarrer », traduite, avec la consigne pour l'administrateur (texte copiable) ; même texte sur la sortie d'erreur. Vérifiée en FR et EN (rendu GTK Broadway), pkexec absent : message et code 1 |

## Signatures

| | Nom | Date | Visa |
|---|---|---|---|
| Recette menée par | | | |
| Pour le client | | | |
