# Annexe F — Spécification technique

> Documentation SecMet — v0.6.9
>
> **Note** — Ce document décrit l'architecture et le fonctionnement technique du logiciel. Les besoins sont décrits dans les [annexes A](Annexe_A_besoins_fonctionnels.md) et [B](Annexe_B_besoins_non_fonctionnels.md), la clé USB et les lots dans l'[annexe M](Annexe_M_cle_live_lots.md), les mises à jour et la publication dans l'[annexe N](Annexe_N_mises_a_jour.md).

| Champ | Valeur |
|-------|--------|
| **Produit** | SecMet |
| **Version logicielle** | 0.6.9 |
| **Identifiant application** | `com.secmet` |
| **Paquet Debian** | `secmet` |
| **Statut du document** | Spécification technique (v3) |
| **Date** | 19 novembre 2026 |
| **Licence** | GPL-3.0-or-later (nom et logo : marque, voir Annexe J) |

---

## 1. Introduction

### 1.1 Contexte

Lors du reconditionnement, du recyclage ou de la mise au rebut de matériel informatique, les données résiduelles sur les disques peuvent rester récupérables après un simple formatage. Les ateliers professionnels ont besoin d'un outil fiable pour **effacer définitivement** le contenu des supports et **documenter** chaque opération, sur le banc lui-même, sans dépendre d'un serveur distant.

**SecMet** répond à ce besoin : application graphique Linux destinée à un **banc d'effacement en atelier**, où l'opérateur branche un ou plusieurs disques, consulte leur identification et leur état, lance l'effacement décidé par le moteur selon les capacités du disque, puis génère un certificat PDF signé.

### 1.2 Objectifs du produit

1. **Effacement irréversible** aligné sur NIST SP 800-88 : commandes firmware (Purge) d'abord, écriture hôte (Clear) en dernier, chaque étape validée par relecture.
2. **Traçabilité** : journaux détaillés, attestation JSON signée par disque, certificat PDF vérifiable hors ligne.
3. **Simplicité d'usage** : flux entièrement graphique, une seule action par session.
4. **Visibilité sur les disques** : identité firmware, capacités, SMART, protections, verdict du moteur, progression.
5. **Autonomie du banc** : aucun outil externe, aucun serveur.
6. **Sécurité opérationnelle** : protection du disque système, confirmations explicites, helper privilégié à surface minimale.
7. **Mobilité** : clé USB SecMet démarrable, lots persistants d'une machine à l'autre, certificats signés par une clé propre à chaque clé USB.

### 1.3 Historique

- v0.1/v0.2 (`shred-graphique` puis SecMet) : orchestration d'outils externes (`shred`, `hdparm`, `nvme-cli`, `smartctl`, `blkid`), certificat HTML rendu par Chromium.
- **v0.3.0** : accès matériel natifs (crate `secmet-device`), moteur de décision NIST (`secmet-core`), daemon privilégié à protocole (`secmet-helper`), attestation signée et PDF natif (`secmet-attest`), AppImage, réglages, interface traduite.
- **v0.3.1 à v0.3.13** : vérification des mises à jour (`latest.json` signé) puis installation depuis l'application ; sort du support et « Marquer à détruire » ; lots persistants avec journal chaîné et manifeste signé ; clé USB SecMet (image `secmet-key_<version>_x86_64.img.xz` et livrable `secmet-live_<version>_x86_64.tar` publiés à chaque release), horloge du poste, nettoyage de la clé ; outil SecMet Clé USB pour Linux.
- **v0.4.0** (12 novembre 2026) : SecMet Clé USB pour Windows (`.exe`), complétion de la GPT pendant l'écriture de la clé, convention de version unique (annexe N).
- **v0.4.1** (20 novembre 2026) : classement NIST SP 800-88 Rev. 2, installation d'une mise à jour bloquée pendant une opération ou un lot ouvert, clé de signature jamais recréée en silence et clé publique jointe aux livrables, fenêtres « À propos », `.exe` autonome, `.rpm` Fedora 44, `secmet-verify` et `secmet-release` en binaires autonomes.
- **v0.5.0 et v0.5.1** (23 et 24 novembre 2026) : clé USB sur Debian 13 (Secure Boot avec les autorités Microsoft 2011 et 2023), auto-contrôle signé du système de la clé, partitions système et données cachées à Windows, rebranchement de la clé après la veille, verrou exclusif du disque pendant tout l'effacement ; AppImage revue (installation du composant système en un mot de passe), interface et PDF retouchés.
- **v0.6.0 à v0.6.2** (27 novembre au 1er décembre 2026) : SecMet Regroupement (`secmet-consolidate`, annexe M §M.12), certificats d'un poste dans `~/Documents/SecMet-Certificats`, livrables d'un lot rangés en `groupe/`, `certificats/`, `preuves/`, liste des machines par numéro de série.
- **v0.6.3 à v0.6.5** (1er au 7 décembre 2026) : corrections de l'audit du code du 1er décembre (paquet de mise à jour dans un dossier privé, relecture des témoins avant la commande firmware, liste de confiance dans le regroupement, zones cachées ATA, droits udisks2 de la clé, montage par la clé démarrée, lots refusés s'ils sortent de leur dossier), ed25519-dalek 3.
- **v0.6.6 et v0.6.7** (7 décembre 2026) : serde_json corrigé (RUSTSEC-2026-0650) ; réserves de la recette de la 0.6.6 (numéro de certificat d'un disque relancé, `secmet-verify --manifest` depuis le dossier du lot, date des PDF de lot, fuseau de la date PDF, libellés traduits).
- **v0.6.8** (11 décembre 2026) : corrections de l'audit de sécurité du 7 décembre et de l'audit de logique du 8 décembre : disque échangé refusé avant l'effacement, aucun certificat écrasé ni dupliqué par une relance, liaison perdue ou arrêt jamais classés « à détruire », numéros de série d'usine génériques, journal du lot qui fait foi, zones cachées (retrait de la HPA par le noyau, bouton « Retirer la zone cachée »), sortie du mode Failure du sanitize, espaces de noms NVMe actifs, version de la clé qui ne démarre pas écartée, paquet de mise à jour revérifié en root, root n'écrivant plus dans les dossiers de l'opérateur, veilleur de la clé, SecMet Clé USB revérifiant l'image en root, SecMet Regroupement plus strict ; campagne de test des rc1 à rc3 : PolicyKit de la clé en refus par défaut, état SMART global déduit des seuils derrière un pont USB, MBR reconnue seulement avec des indicateurs d'amorçage valides (motif d'effacement Seagate), palette sombre propre et police Noto Sans.
- **v0.6.9** (15 décembre 2026) : zone cachée (HPA) retirée automatiquement au lancement de l'effacement, avant l'ouverture de la session de certificats et de l'entrée du lot (le bouton « Retirer la zone cachée » disparaît ; un retrait impossible laisse le disque intact, « à relancer ») ; PDF de lot : carte « Attestations signées » tracée une seule fois, après la fin du tableau, colonnes mesurées sur des valeurs réelles ; documentation opérateur en cinq fiches (`docs/doc_opérateur/`).

Les journaux de `shred-graphique` sont migrés automatiquement vers `~/.secmet_logs/`.

### 1.4 Public cible

| Profil | Rôle |
|--------|------|
| **Opérateur atelier** | Branche les disques, sélectionne les cibles, lance l'effacement, génère le certificat |
| **Administrateur système** | Installe le `.deb`, le `.rpm` ou l'AppImage, ou écrit la clé SecMet avec SecMet Clé USB ; vérifie PolicyKit, choisit la topologie du banc |
| **Intégrateur / auditeur** | Vérifie les attestations signées (`secmet-verify`), consulte les journaux |

### 1.5 Documents connexes

| Document | Rôle |
|----------|------|
| [README.md](../../README.md) | Installation et référence technique |
| [Annexe G — Guide utilisateur](Annexe_G_guide_utilisateur.md) | Procédure atelier |
| [Annexe H — Déploiement du banc](Annexe_H_deploiement_banc.md) | Déploiement (dédié, clé SecMet, live, PXE, AppImage) |
| [Annexe E — Normes](Annexe_E_normes_conformite.md) | Positionnement normatif |
| [Annexe J — Licences](Annexe_J_licences_tierces.md) | Conformité distribution |
| [Annexe M — Clé live et lots](Annexe_M_cle_live_lots.md) | Clé USB SecMet, lots persistants, horloge |
| [Annexe N — Mises à jour](Annexe_N_mises_a_jour.md) | Canal signé, installation, chaîne de publication |
| [Fabriquer sa clé](../Fabriquer_sa_cle.md) | Écriture de la clé avec SecMet Clé USB |

---

## 2. Périmètre

### 2.1 Fonctionnalités incluses

- Inventaire des disques par sysfs (transport SATA/SAS/USB/NVMe/virtio, taille, partitions, `rotational`), protections (racine, montages, swap, LVM/RAID/dm tracés par `slaves/`).
- Identification firmware : IDENTIFY DEVICE (ATA, via SG_IO), Identify Controller / Namespace (NVMe), journal sanitize, SMART (attributs ATA avec seuils, page Health NVMe). Quand un pont USB-SATA ne transmet pas le verdict SMART RETURN STATUS, l'état global est déduit des attributs : en échec si une valeur est inférieure ou égale à son seuil non nul, inconnu si aucun seuil n'est lu (0.6.8).
- Plan d'effacement par disque (moteur aligné sur NIST SP 800-88 ; politique par défaut `nist-800-88r1`, politique `nist-800-88r2` disponible dans le moteur, voir [Annexe E §4.1](Annexe_E_normes_conformite.md#41-nist-sp-800-88)) : Purge firmware, replis explicites, dégradation annoncée, écriture hôte en dernier.
- Exécution par le helper : canaris avant commande firmware, sanitize sondé, Format NVM et SECURITY ERASE UNIT bloquants avec progression temporelle, écriture hôte `O_EXCL | O_DIRECT` avec débit et ETA, relecture d'échantillons, recherche de signatures résiduelles.
- Sélection multiple, effacements en parallèle, Stop, relance des échoués.
- Dégel SATA (bouton **Dégeler**, veille système), déverrouillage ATA avec mot de passe connu, levée automatique des mots de passe posés par SecMet.
- Certificat PDF natif (une page par disque ou lot) rédigé dans la langue de l'interface (fr, en, de), attestation JSON canonique signée Ed25519, QR code, vérificateur `secmet-verify` avec clés de confiance.
- Validation TestDisk optionnelle (lecture seule).
- Sort du support à l'issue de chaque opération (réemploi, destruction recommandée ou requise, à relancer), « Marquer à détruire » pour un disque non effaçable, bordereau de destruction dans le PDF de lot.
- Lots persistants (`src/lot.rs`, `src/ui/lot_ui.rs`) : ouverture, reprise, doublons, clôture avec PDF groupé et manifeste signé (`secmet-attest::manifest`, `secmet-verify --manifest`), abandon d'un lot sans disque effacé ; toujours actifs sur la clé, activables par réglage sur un poste installé ([Annexe M](Annexe_M_cle_live_lots.md)).
- Clé USB SecMet : image publiée à chaque release, partitions `SECMET-DATA` (données, clé de signature propre à la clé) et `SECMET-EXP` (livrables), mise à jour de SecMet au démarrage depuis le magasin `app/`, contrôle de l'horloge du poste (`src/clock.rs`), nettoyage de la clé (`src/key_cleanup.rs`).
- Mises à jour : vérification de `latest.json` signé, puis **Installer la mise à jour** (téléchargement, vérification de `SHA256SUMS` signé et de l'empreinte, installation du `.deb` ou du `.rpm` sous `pkexec`, `src/update_install.rs` ; `.rpm` choisi parmi les `fcN` de `SHA256SUMS` selon la Fedora du poste) et **Relancer SecMet** ; bloquée pendant toute opération et tant qu'un lot est ouvert (`src/busy.rs`), absente dans une AppImage ([Annexe N](Annexe_N_mises_a_jour.md)). Blocage par le lot vérifié sur la clé le 2026-12-15 (clé en 0.6.8, 0.6.9 annoncée) : lot ouvert → mise à jour refusée ; lot clôturé → mise à jour acceptée.
- SecMet Clé USB (`crates/secmet-key-writer`) : écriture de l'image de la clé sous Linux et Windows, après vérification de la signature de la release puis de l'empreinte de l'image.
- SecMet Regroupement (`crates/secmet-consolidate`) : regroupement des lots clôturés de plusieurs clés en un livrable, sous Linux et Windows (Annexe M §M.12).
- Réglages : langue (fr, en, de), logo des certificats, nom de l'opérateur par défaut, passes HDD, mode lot, vérification automatique des mises à jour ; sur la clé, recopie des lots clôturés sur l'export et nettoyage.
- Journalisation sous `~/.secmet_logs/` (0700/0600), migration depuis `shred-graphique`.
- Distribution : paquets `.deb` (Ubuntu 24.04 et 22.04) et `.rpm` (construit pour Fedora 44, et pour Fedora 42 le temps de la transition en 0.4.1), AppImage (composant système installé au premier lancement ; contient aussi `secmet-verify` et `secmet-release`), binaires Linux autonomes `secmet-verify` et `secmet-release`, image de la clé SecMet (`.img.xz`), livrable de fabrication de la clé (`.tar`), SecMet Clé USB (AppImage Linux et `.exe` Windows) ; `SHA256SUMS`, `SHA256SUMS.sig` et `latest.json` signés avec la clé de version.

### 2.2 Hors périmètre

| Exclusion | Justification |
|-----------|---------------|
| Effacement du disque système (racine `/`) | Protection de la machine atelier |
| Commandes firmware à travers un pont USB | Acquittements non fiables des SATL de ponts ; écriture hôte (Clear) uniquement |
| Contournement d'un verrou ATA Security sans mot de passe | Jamais tenté : mot de passe du propriétaire ou destruction physique |
| Annulation d'un Format NVM ou d'un SECURITY ERASE UNIT lancé | Commandes bloquantes dans le pilote |
| Gestion centralisée multi-postes, effacement distant | Application locale |
| Infrastructure PXE clé en main | Le client provisionne son banc réseau ([Annexe H](Annexe_H_deploiement_banc.md)) ; la clé USB SecMet, elle, est livrée prête à écrire |

### 2.3 Topologies de banc

| Topologie | Rôle du réseau | Cas d'usage | Livrable |
|-----------|----------------|-------------|----------|
| **Machine dédiée** | Optionnel | Atelier fixe, référence | `.deb` |
| **Clé SecMet** | Non requis | Effacement sur place (laptops), lots d'une machine à l'autre | Image de clé SecMet (`secmet-key_<version>_x86_64.img.xz`), écrite avec SecMet Clé USB |
| **Live générique** | Non requis | Live maison du client | AppImage ou `.deb` sur le live |
| **PXE** | Boot initial | Parc homogène | AppImage ou `.deb` dans l'image |

---

## 3. Acteurs et cas d'usage

```mermaid
flowchart TB
    operateur[OperateurAtelier]
    admin[AdminSysteme]
    auditeur[Auditeur]
    gui[secmet_GTK4]
    helper[secmet_helper_serve]
    noyau[Noyau_SG_IO_ioctl_NVMe_sysfs]
    verify[secmet_verify]

    operateur -->|"sélectionne, lance, génère PDF"| gui
    gui -->|"socket Unix NDJSON, jetons"| helper
    helper -->|"IDENTIFY, SANITIZE, SECURITY ERASE, Format NVM, lectures/écritures O_EXCL"| noyau
    admin -->|"installe .deb / AppImage, policy Polkit"| gui
    auditeur -->|"JSON signé ou QR"| verify
```

| ID | Intitulé | Préconditions | Résultat attendu |
|----|----------|---------------|------------------|
| **UC-01** | Démarrer une session | Application installée, `pkexec` setuid | Helper lancé après un mot de passe, inventaire affiché sans bloquer la fenêtre |
| **UC-02** | Rafraîchir les disques | Session active | Inventaire relu, scans relancés ; refusé pendant un effacement |
| **UC-03** | Effacer un ou plusieurs disques | Verdict `ready`, disques non protégés | Plan exécuté, statut, validation et rapport par disque |
| **UC-04** | Dégeler un disque SATA | Disque gelé (ATA frozen), aucun job en cours | Veille, ré-identification, gel levé |
| **UC-05** | Déverrouiller un disque ATA | Mot de passe connu | SECURITY UNLOCK puis DISABLE PASSWORD |
| **UC-06** | Arrêter un effacement | Écriture hôte ou sanitize en cours | Arrêt entre deux blocs ou deux sondages ; firmware bloquant non interrompu |
| **UC-07** | Consulter l'état d'un disque | Scan effectué | Identité, capacités, SMART, verdict |
| **UC-08** | Générer le certificat | Tous les jobs terminés | PDF et attestations signées dans le dossier de sortie : `~/Documents/SecMet-Certificats/` ou dossier choisi, repli sur le défaut s'il est indisponible (sur la clé : `logs/certificates/`, copiés sur `SECMET-EXP`) |
| **UC-09** | Vérifier un certificat | JSON ou QR, clé de confiance | `secmet-verify` : signature et confiance de la clé |
| **UC-10** | Valider par TestDisk | Au moins un succès | Verdict dans le dialogue, journal archivé |
| **UC-11** | Régler langue, logo et opérateur | Aucune opération en cours | Fenêtre reconstruite ; PDF suivants rédigés dans la langue choisie, avec le logo choisi ; nom de l'opérateur pré-rempli |
| **UC-12** | Installer le composant (AppImage) | Composant absent ou différent | Helper, policy et TestDisk installés par pkexec |
| **UC-13** | Travailler en lot | Mode lot actif (toujours sur la clé) | Lot ouvert, repris ou nouveau ; une entrée par machine (clé) ou par session de disques (poste) ; certificats rangés dans `lots/<id>/certificates/` |
| **UC-14** | Clôturer ou abandonner un lot | Lot ouvert, aucune opération en cours | Clôture : PDF groupé, manifeste signé, archive, copie sur `SECMET-EXP` depuis la clé ; abandon (aucun disque effacé) : archive sans certificat groupé ni manifeste |
| **UC-15** | Marquer un disque à détruire | Disque non effaçable (verrou ATA sans mot de passe, média en lecture seule) | Certificat « destruction physique requise » avec la raison, aucun contournement |
| **UC-16** | Installer une mise à jour | Version plus récente annoncée, `apt` ou `dnf` présent, hors AppImage, aucune opération en cours (`src/busy.rs`), aucun lot ouvert | Paquet vérifié puis installé sous pkexec ; **Relancer SecMet** ; sinon raison affichée et, lot ouvert, **Clôturer le lot…** |
| **UC-17** | Écrire une clé SecMet | SecMet Clé USB, image de la release, clé USB amovible de 12 Go ou plus | Signature et empreinte vérifiées, clé écrite, GPT complétée |
| **UC-18** | Corriger l'horloge (clé) | Horloge non synchronisée et antérieure aux références | Date saisie appliquée à l'application seulement ; réserve sur les certificats |

---

## 4. Exigences fonctionnelles

### 4.1 Inventaire et identification

| ID | Exigence | Critère de validation |
|----|----------|----------------------|
| **EF-01** | Lister les disques physiques depuis `/sys/block` (exclure loop, ram, dm, md) avec transport, taille, partitions | Seuls les disques entiers apparaissent, transport correct |
| **EF-02** | Rattacher à chaque disque ses protections : hôte de la racine, montages, swap, membre de volume (via `slaves/`) | Disque protégé INDISPONIBLE avec motif ; `root_traced` faux signalé par un bandeau |
| **EF-03** | Identifier par firmware : IDENTIFY DEVICE (ATA) ou Identify Controller/Namespace (NVMe), SMART, journal sanitize | Modèle, série, firmware, capacités et état ATA Security exacts |
| **EF-04** | Classer le média (HDD/SSD) par le mot 217 d'IDENTIFY, repli sur `rotational` sysfs | Un HDD ancien sans mot 217 reste HDD |
| **EF-05** | Ne jamais envoyer de commande firmware à travers un pont USB | Transport USB : écriture hôte seulement |

### 4.2 Décision et exécution

| ID | Exigence | Critère de validation |
|----|----------|----------------------|
| **EF-06** | Refuser le disque hébergeant `/`, les disques montés, le swap, les membres de volumes, les médias en lecture seule | Verdict `refused` avec motifs ; helper refuse `ExecutePlan` |
| **EF-07** | Produire un plan : primaire, replis ordonnés, méthodes écartées avec consigne, dégradation, recommandations de destruction (SMART) | Plan visible dans le dialogue de confirmation et dans le certificat |
| **EF-08** | Poser des canaris (ChaCha20, seed de session) sur un échantillon avant toute commande firmware, les relire avant la commande (0.6.3 : un disque qui ne les enregistre pas fait échouer l'étape, critère `CanaryNotWritten`, disque à détruire) et vérifier leur disparition | Un firmware qui acquitte sans effacer fait échouer l'étape |
| **EF-08b** | Zones cachées ATA (0.6.4, audit du 2026-12-01, point 8 ; sort revu en 0.6.8, audit de logique du 2026-12-08, M4) : mesurer la capacité native (READ NATIVE MAX ADDRESS, HPA) et d'usine (DEVICE CONFIGURATION IDENTIFY, DCO) ; une zone qui subsiste est notée au plan (`HiddenAreaRemains`, affichée à la confirmation), la partie visible est effacée mais aucune catégorie n'est revendiquée (issue en échec, raison `HiddenAreaNotErased`). Sort : **HPA seule → à relancer**, consigne « relancer avec le disque sur un port SATA natif (SecMet retire la zone cachée au lancement), ou démarrer le poste sur la clé SecMet » (`RemoveHiddenArea`) ; **DCO** (que ni SecMet ni la clé ne retirent) ou disque en mauvais état → **destruction requise**. Mesure refusée par le disque alors qu'il annonce HPA ou DCO (`HiddenAreaUnchecked`) : aucune zone n'est présumée, réserve « zones cachées non contrôlées » sur le certificat. Référence : NIST SP 800-88 Rev. 1, annexe A (réinitialiser HPA, DCO et Accessible Max Address avant d'effacer : leur présence empêche de vérifier l'effacement même quand la commande les couvre) ; Rev. 2 §4.5.2 (une partie du support inaccessible remet l'effacement en cause : le refaire par une autre technique ou passer à une méthode plus sûre). Retrait de la HPA avant l'effacement (0.6.8, option D, la plus proche de la Rev. 1 annexe A) : sur la clé, le noyau démarre avec `libata.ignore_hpa=1` et retire les HPA à la détection des disques ; sur un poste installé, SecMet fait faire le même retrait au noyau au lancement de l'effacement (0.6.9 ; bouton **Retirer la zone cachée** en 0.6.8), pour chaque disque sélectionné qui porte une HPA seule hors pont USB, annoncé par la ligne du disque et par la confirmation de l'effacement ; un disque à la fois, avant l'ouverture de la session de certificats et de l'entrée du lot et avant tout effacement : le helper vérifie identité, protections et détenteurs comme avant un effacement, passe `ignore_hpa` à 1, retire le disque (`device/delete`) puis rebalaye son port (`scsi_host/hostN/scan`), remet `ignore_hpa` à sa valeur d'origine quoi qu'il arrive et contrôle le numéro de série du disque revenu ; l'application relit le disque (même numéro de série ; un disque sans numéro de série n'est pas traité), la sélection et la liste prennent sa nouvelle inspection, et la ligne « Zone cachée (HPA) retirée avant effacement : avant → après secteurs visibles » est écrite au journal et au fichier du disque, dont l'empreinte est signée avec le certificat. Retrait impossible (HPA verrouillée par le BIOS, disque revenu sous un autre nom, port non SATA, relecture impossible) : le disque n'est pas effacé, issue en échec « à relancer » (`HiddenAreaNotErased`) avec la marche à suivre ; les autres disques partent. Retrait volatil (SET MAX ADDRESS non permanent, rien n'est écrit sur le média), valable jusqu'au prochain cycle d'alimentation du disque. HPA verrouillé par le BIOS → zone toujours présente, signalée. SecMet ne modifie jamais un DCO, ni une HPA derrière un pont USB ou un contrôleur SAS | Banc, 2026-12-03, SSD SK hynix SC210 avec HPA de 1 Gio : HPA gardé par le noyau → confirmation « zone cachée hors d'atteinte », issue « À DÉTRUIRE » (sort revu en 0.6.8, vérifié le 2026-12-15) ; HPA retiré par le noyau (`ignore_hpa`) → disque vu entier (128 Go), effacement certifié, marqueurs de fin de disque à zéro ; banc, 2026-12-08, même SSD, HPA volatile de 1 Gio posé puis vu par le noyau (118,2 Gio) : bouton « Retirer la zone cachée » → 250 069 680 secteurs au lieu de 247 972 528, `ignore_hpa` revenu à 0, effacement « PROCÉDURE COMPLÈTE » sans réserve, disque toujours entier après l'effacement ; banc, 2026-12-15, 0.6.9-rc1, même SSD, HPA volatile de 1 Gio posé (118,2 Gio vus) et repère écrit dans la zone cachée : effacement sans retrait → « ÉCHEC, à relancer », raison `HiddenAreaNotErased`, consigne `RemoveHiddenArea` (et non « À DÉTRUIRE ») ; puis bouton « Retirer la zone cachée » et relance → 128 Go, « PROCÉDURE COMPLÈTE » sans réserve, repère relu à zéro ; banc, 2026-12-15, 0.6.9-rc2, même SSD, HPA volatile de 1 Gio et repère dans la zone cachée : retrait automatique au lancement (247 972 528 → 250 069 680 secteurs, ligne au journal et au fichier du disque), « PROCÉDURE COMPLÈTE » à 128 Go, repère relu à zéro, `ignore_hpa` revenu à 0 ; banc, 2026-12-15, 0.6.9, lancement mixte, même SSD (HPA volatile de 1 Gio et repère) avec un disque dur sans zone cachée (ST500DM002, 500 Go) : retrait automatique sur le SSD, puis les deux effacements partent ensemble une seconde après ; SSD « PROCÉDURE COMPLÈTE » à 128 Go en 1 s, repère relu à zéro ; disque dur « PROCÉDURE COMPLÈTE » en 3031 s, une seule étape ; les deux disques au même rapport de session, `ignore_hpa` revenu à 0 |
| **EF-09** | Exécuter les plans en parallèle, un job par disque, ouverture `O_EXCL | O_DIRECT` et ré-identification avant écriture | Deux disques effacés simultanément ; nœud recréé entre-temps refusé |
| **EF-10** | Publier la progression : étape, phase, pourcentage, octets, débit, ETA, annulable | Barre et texte mis à jour ; Stop grisé pendant une commande non annulable |
| **EF-11** | Annuler entre deux blocs ou deux sondages ; ne jamais interrompre une relecture après succès firmware | Statut ARRÊTÉ ; relecture complète |
| **EF-12** | Dégel (bouton **Dégeler**) par veille système, refusé pendant un job | Gel ATA levé après reprise |
| **EF-13** | Valider chaque étape : relecture d'échantillons (canaris, motif attendu, zéros), signatures résiduelles en tête et queue (une MBR n'est reconnue qu'avec `0x55AA`, une entrée typée et des indicateurs d'amorçage `0x00` ou `0x80` sur les quatre entrées, comme libblkid : le motif `33 CC 55 AA` qu'un Seagate ST500DM002 écrit en ATA Security Erase amélioré passait pour une table de partitions jusqu'à la 0.6.7) | Verdict de validation dans journaux et certificat |
| **EF-14** | SECURITY ERASE UNIT : mot de passe aléatoire enregistré dans le coffre avant SET PASSWORD, levé après ; levée automatique au scan suivant si interrompu | Disque jamais laissé verrouillé par SecMet ; refus consigné, entrée mise de côté |

### 4.3 Traçabilité et certificat

| ID | Exigence | Critère de validation |
|----|----------|----------------------|
| **EF-15** | Journaliser chaque session sous `~/.secmet_logs/sessions/<ID>/` (0700/0600) | `journal.log` et `<disque>.log` créés, en français |
| **EF-16** | Produire un rapport JSON de session | `session_report_<date>.json` |
| **EF-17** | Générer un certificat PDF natif (PDF 1.4, polices standard, encodage WinAnsi, JPEG du logo) dans la langue de l'interface | Une page par disque ou tableau de lot ; libellés fr, en ou de sans troncature |
| **EF-18** | Signer chaque attestation (JSON canonique, Ed25519) et l'incorporer en QR (Base45, version ≤ 24) | `secmet-verify` valide le JSON et le QR |
| **EF-19** | Porter la catégorie NIST réellement obtenue et les réserves (USB, dégradation, série absente, hôte non identifié, espaces de noms NVMe non couverts, zones cachées non contrôlées) | Catégorie « non classé » sans relecture ou en cas d'échec |
| **EF-20** | Inclure l'identité du banc (DMI via sysfs) | Fabricant, modèle, série |
| **EF-21** | Activer « Générer le PDF » uniquement quand tous les jobs sont terminés | Bouton grisé pendant les effacements |

### 4.4 Réglages, identité, migration

| ID | Exigence | Critère de validation |
|----|----------|----------------------|
| **EF-22** | Migrer `~/.shred_graphique_logs/` vers `~/.secmet_logs/` | Données accessibles après premier lancement |
| **EF-23** | Interface traduite fr/en/de ; certificats PDF et textes libres de l'attestation dans la langue de l'interface au moment de la génération ; journaux en français | Changement immédiat, verrouillé pendant une opération ; tests de complétude des traductions et de largeur des libellés du PDF |
| **EF-24** | Logo des certificats configurable (conversion JPEG, bornes 8192 px / 128 Mio) | Logo visible en en-tête des PDF suivants |
| **EF-25** | Logo SecMet dans l'interface et par défaut sur le PDF ; icône dédiée au lanceur | Visible dans les deux livrables |
| **EF-26** | Nom de l'opérateur par défaut enregistré dans les réglages | Pré-rempli dans le dialogue « Générer le PDF », modifiable à chaque génération |
| **EF-27** | Vérifier le canal de publication (`latest.json` signé par une clé de version intégrée) au démarrage et toutes les 24 h, hors ligne non bloquant, désactivable | Point jaune sur Réglages et section Mises à jour si une version plus récente est annoncée ; annonce non signée ou clé inconnue ignorée |
| **EF-28** | Installer une mise à jour depuis les Réglages : télécharger `SHA256SUMS` et sa signature, vérifier la signature, télécharger le paquet du poste, comparer son empreinte, installer sous `pkexec` ; bouton visible seulement si `apt-get`/`dpkg` ou `dnf`/`rpm` est présent et qu'aucune opération n'est en cours | Rien n'est exécuté sans empreinte vérifiée ; **Relancer SecMet** après succès ; sur la clé, paquet rangé dans `SECMET-DATA/app/<version>/` |
| **EF-29** | Dossier de sortie des certificats au choix sur un poste installé (`output.rs`) : PDF et attestations hors lot, copie des livrables d'un lot à la clôture dans `<sortie>/<LOT>/` ; dossier jamais créé par SecMet ; refusé s'il est dans les données internes ou non inscriptible ; repli sur `~/Documents/SecMet-Certificats` si absent, démonté (point de montage retenu au choix) ou non inscriptible ; sans objet sur la clé (sortie `SECMET-EXP`) | Repli signalé dans la fenêtre de fin ; « Ouvrir le dossier » ouvre le dossier réellement écrit ; tests `output::tests` |

### 4.5 Lots, clé USB et sort du support

| ID | Exigence | Critère de validation |
|----|----------|----------------------|
| **EF-29** | Lot persistant : `lot.json`, journal `journal.ndjson` chaîné par empreintes SHA-256, écritures forcées sur le support, reprise d'une entrée interrompue, contrôle de doublon | Modifier ou supprimer une ligne du journal casse la chaîne ; une entrée restée « en cours » est signalée au démarrage suivant |
| **EF-30** | Clôture : PDF groupé régénéré depuis les attestations signées, manifeste signé `<LOT-ID>-manifest.json`, archivage en lecture seule, copie sur `SECMET-EXP` depuis la clé seulement | `secmet-verify --manifest` détecte une attestation manquante, modifiée ou en trop |
| **EF-31** | Abandon d'un lot sans aucun certificat enregistré | Événement `lot_abandoned`, lot archivé sans manifeste, rien copié sur l'export |
| **EF-32** | Sort du support signé dans l'attestation (`disposition`, `disposition_reasons`) et imprimé ; « Marquer à détruire » pour un disque verrouillé sans mot de passe ou en lecture seule | Badge **À DÉTRUIRE**, bordereau de destruction dans le PDF de lot |
| **EF-33** | Mode clé (`SECMET_DATA_DIR`) : données, clé de signature et coffre ATA sur `SECMET-DATA` ; contrôle de l'horloge ; nettoyage de la clé en trois groupes, refusé tant qu'un lot est ouvert ou qu'un lot clôturé n'a pas sa copie sur l'export | `config/`, `app/`, `vault/` et `logs/system` jamais touchés par le nettoyage |
| **EF-34** | SecMet Clé USB : vérifier la signature de la release puis l'empreinte de l'image avant toute écriture ; ne proposer que des disques amovibles de 12 Go ou plus, sans partition système montée ; compléter la GPT (copie de secours au bout de la clé) pendant l'écriture | Image non signée ou modifiée refusée ; clé démarrable avec sa table GPT complète |
| **EF-35** | SecMet Regroupement : regrouper les lots clôturés de plusieurs clés ; refuser un lot sans manifeste, falsifié ou incomplet ; compter un disque repassé une fois (dernier succès) ; recopier les fichiers d'origine à l'identique ; synthèse PDF et index non signés (Annexe M §M.12) | Tests `consolidation` et `pdf::grouped` ; R-48, R-49 |
| **EF-36** | Livrables rangés par type dans le dossier de chaque lot (export de la clé, dossier des certificats d'un poste) et hors lot : `groupe/` (PDF groupé), `certificats/` (PDF uniques, avec le numéro de série du portable sur la clé), `preuves/` (manifeste, attestations, JSON du lot, clé publique) ; lots livrés à plat avant la 0.6.2 toujours lus (regroupement, vérification, recopie, nettoyage), jamais déplacés | Tests `layout`, `lot::tests`, `consolidation::tests` ; R-50 |

---

## 5. Exigences non fonctionnelles

| ID | Catégorie | Exigence |
|----|-----------|----------|
| **ENF-01** | Sécurité | Élévation via PolicyKit uniquement (`com.secmet.pkexec.helper`, `auth_admin_keep`) ; pas de repli `sudo` |
| **ENF-02** | Sécurité | Helper : socket `/run/secmet/helper.sock` (0700), jeton de démarrage, jetons par disque liés au devnum, au numéro de série et à l'empreinte firmware, 10 min de validité, 32 connexions, délais de lecture/écriture, options CLI refusées sous pkexec, arrêt automatique après 10 min d'inactivité |
| **ENF-03** | Sécurité | Ouverture des disques `O_EXCL | O_DIRECT | O_NOFOLLOW`, cohérence devnum sysfs / nœud ouvert, aucune commande firmware sur un disque tenu par un job |
| **ENF-04** | Sécurité | Aucun `unwrap`/`expect` en production, `unsafe` confiné à `secmet-device::sys` et `aligned`, `panic = abort` |
| **ENF-05** | Traçabilité | Attestations signées Ed25519, clé privée 0600, vérificateur n'acceptant que des clés de confiance |
| **ENF-06** | Portabilité | Debian/Ubuntu/Mint amd64 (paquets Ubuntu 24.04 et 22.04), Fedora (`.rpm`), GTK 4 ; AppImage assemblée dans Ubuntu 24.04 (glibc ≥ 2.39) |
| **ENF-07** | Performance | Écriture hôte par blocs de 4 Mio alignés, débit affiché ; release LTO |
| **ENF-08** | Robustesse | Délais sur chaque commande firmware (30 s IDENTIFY, durée annoncée pour SECURITY ERASE), fil GTK jamais bloqué par une invite Polkit |
| **ENF-09** | Robustesse | Décodage borné des réponses (sense, journaux NVMe, TestDisk), listes et chaînes du PDF tronquées |
| **ENF-10** | Maintenabilité | Sept crates (dont `secmet-key-writer` et `secmet-consolidate`, construites à part), environ 310 tests unitaires, clippy strict, `cargo fmt`, intégration continue GitHub Actions (tests, audit, fuzzing de neuf décodeurs, paquets) |
| **ENF-11** | Accessibilité | Interface et certificats en français, anglais, allemand ; avertissements explicites |
| **ENF-12** | Autonomie | Aucun outil externe hors TestDisk (optionnel, embarqué) |

---

## 6. Architecture technique

### 6.1 Stack technologique

| Couche | Technologie |
|--------|-------------|
| Langage | Rust 2021 (rust-version 1.80 ; 1.95 pour `secmet-key-writer` et `secmet-consolidate`) |
| Interface graphique | GTK 4 (`gtk4` 0.9, `glib` 0.20) ; SecMet Clé USB : `egui`/`eframe` 0.37 (OpenGL sous Linux, `wgpu` sur Direct3D 12 sous Windows) |
| Accès matériel | `libc` (ioctl `SG_IO`, `NVME_IOCTL_ADMIN_CMD`), sysfs |
| Cryptographie | `chacha20` (canaris), `sha2`, `ed25519-dalek`, `zeroize` |
| Certificat | Rendu PDF 1.4 maison, `qrcode`, Base45 maison, `flate2` (zlib) |
| Sérialisation | serde / serde_json |
| Images (logo) | `image` 0.25 |
| Réseau (mises à jour) | `ureq` 2 + `rustls` (HTTPS, racines embarquées) |
| Privilèges | PolicyKit + `pkexec` |
| Packaging | Debian `.deb`, Fedora `.rpm`, AppImage (linuxdeploy dans un conteneur Ubuntu 24.04) ; image de la clé (debootstrap Ubuntu 24.04, `packaging/live/`) ; `.exe` Windows de SecMet Clé USB (compilation croisée MinGW) |
| Intégration continue | GitHub Actions : `ci.yml` (fmt, clippy, tests, `cargo audit`, shellcheck), `fuzz.yml` (cargo-fuzz), `package.yml` (paquets installés et testés en conteneur ; sur un tag `vX.Y.Z`, construction des quatorze fichiers de la release, signature avec la clé de version et publication ; tag `vX.Y.Z-rcN` : construction sans publication) |

### 6.2 Diagramme des composants

```mermaid
flowchart TB
    subgraph gui [Application_secmet]
        ui[src/ui]
        client[helper_client.rs]
        cert[src/certificate]
        settings[settings.rs_i18n_pdf_logo]
        sysinst[system_install.rs]
        lot[lot.rs_lot_ui.rs]
        upd[update.rs_update_install.rs]
        keymode[clock.rs_key_cleanup.rs_paths.rs]
    end
    subgraph attest [secmet_attest]
        model[model.rs]
        sign[sign.rs]
        pdf[pdf.rs_lang.rs_qr.rs]
        manifest[manifest.rs_release.rs]
        verify[secmet_verify]
        release[secmet_release]
    end
    subgraph writer [secmet_key_writer]
        kgui[gui.rs]
        kworker[worker.rs_gpt.rs_image.rs]
    end
    subgraph helper [secmet_helper_serve]
        server[server.rs_sessions]
        runner[runner.rs]
        target[disk_target.rs]
        testdisk[testdisk.rs]
        vault[vault.rs_recovery.rs]
    end
    subgraph core [secmet_core]
        engine[engine.rs]
        canary[canary.rs]
        taxonomy[taxonomy.rs]
    end
    subgraph device [secmet_device]
        ata[ata]
        nvme[nvme]
        sysfs[sysfs_protection_signatures]
        defrozen[defrozen]
    end

    ui --> client
    ui --> cert
    ui --> lot
    ui --> upd
    cert --> attest
    lot --> attest
    upd --> attest
    kgui --> kworker
    writer --> attest
    client -->|NDJSON| server
    server --> runner
    runner --> engine
    runner --> canary
    runner --> target
    target --> ata
    target --> nvme
    server --> sysfs
    server --> defrozen
    server --> testdisk
    server --> vault
```

### 6.3 Binaires et fichiers

| Binaire | Rôle | Emplacement |
|---------|------|-------------|
| `secmet` | Application graphique | `/usr/bin/secmet` |
| `secmet-helper` | Daemon privilégié (`serve`) | `/usr/bin/secmet-helper` |
| `secmet-verify` | Vérification d'attestations et de manifestes de lot | `/usr/bin/secmet-verify` (`.deb`, `.rpm`) ; `usr/bin/secmet-verify` de l'AppImage (`./SecMet_<version>_x86_64.AppImage verify …`) ; binaire autonome `secmet-verify_<version>_x86_64` de la release |
| `secmet-release` | Clé de version, signature et vérification d'une release (`keygen`, `sign`, `verify`) ; utilisé au démarrage de la clé pour vérifier le magasin `app/` | `/usr/bin/secmet-release` (`.deb` et `.rpm`) ; `usr/bin/secmet-release` de l'AppImage (`./SecMet_<version>_x86_64.AppImage release …`) ; binaire autonome `secmet-release_<version>_x86_64` de la release |
| `secmet-key-writer` | SecMet Clé USB, écriture de l'image de la clé | Livrable séparé : `secmet-key-writer_<version>_x86_64.AppImage`, `secmet-key-writer_<version>_x86_64.exe` |
| `secmet-consolidate` | SecMet Regroupement, regroupement des lots de plusieurs clés | Livrable séparé : `secmet-consolidate_<version>_x86_64.AppImage`, `secmet-consolidate_<version>_x86_64.exe` |
| `testdisk` embarqué | Validation optionnelle | `/usr/lib/secmet/bin/testdisk`, bibliothèques sous `/usr/lib/secmet/lib/` |
| Policy | PolicyKit | `/usr/share/polkit-1/actions/secmet.policy` |

### 6.4 Protocole du helper

Le helper est lancé par `pkexec /usr/bin/secmet-helper serve`, imprime `{"socket","bootstrap","ttl_seconds"}` sur stdout, puis sert `/run/secmet/helper.sock` en NDJSON (`{"id","cmd":{...}}` → `{"id","ok"|"error"|"event"}`).

| Commande | Rôle |
|----------|------|
| `Authenticate` | Jeton de démarrage → session |
| `ListDisks`, `HostInfo` | Inventaire sysfs avec protections et `root_traced` ; DMI du banc |
| `ScanDevice` | Identification firmware, capacités, verdict du moteur, jeton de disque ; levée automatique d'un mot de passe SecMet |
| `PrepareCanaries` | Pose des canaris de session |
| `ExecutePlan` | Confirmation (numéro de série ou empreinte), ouverture `O_EXCL`, exécution du plan ; flux d'événements `StepStarted`, `Progress`, `Log`, `StepFinished`, rapport final |
| `Cancel`, `GetStatus` | Annulation coopérative, état d'un job |
| `Unfreeze` | Veille système puis ré-identification (refusé si un job tourne) |
| `Unlock` | SECURITY UNLOCK + DISABLE PASSWORD avec mot de passe fourni |
| `VerifyTestdisk` | TestDisk en lecture seule |
| `Shutdown` | Arrêt, différé tant qu'un job ou une analyse tourne |

Chaque jeton de disque encode `major:minor`, numéro de série et empreinte (SHA-256 du modèle, de la série, du firmware, du WWN et de la taille) ; toute divergence à l'ouverture est une erreur d'identité.

### 6.5 Moteur de décision (`secmet-core`)

Entrée : capacités de la cible (média, transport, ATA/NVMe, santé, protections, échec d'inspection), politique, préférences. Sortie :

- `Refused { reasons }` : protections ou média en lecture seule ;
- `Blocked { reasons, guidance }` : verrouillé, tentatives expirées, sanitize en cours, ou dernier sanitize en échec (mode Failure) sans sanitize disponible ;
- dernier sanitize en échec (mode Failure) : le disque refuse les écritures sur le support mais accepte un nouveau sanitize, qui l'en sort s'il réussit ; le plan ne garde alors que les sanitize (depuis la 0.6.8, audit de logique du 2026-12-08, M3 : le disque restait bloqué pour toujours) ;
- `Ready(plan)` : primaire, replis, exclus (gelé, mot de passe tiers, pont USB, repli hôte interdit), dégradation, recommandations de destruction, notes (espaces de noms NVMe non couverts), santé du support à la décision.

**Verdict final** (`secmet-core::disposition`) : à partir du plan et des traces d'exécution (méthode et issue de chaque étape), une fonction pure conclut sur le **sort du support** — `reusable`, `destroy_recommended`, `destroy_required` ou `retry` — avec ses raisons (codes stables : `SmartFailing`, `UnreadableSectors`, `WritesNotPersisted`, `FirmwareIneffective`, `ReadOnlyMedia`, `LockedWithoutPassword`, `ReallocatedNotOverwritten`, `Cancelled`, `IoError`, `FirmwareFailure`, `NoMethod`, `Blocked`, `Protected`) et les consignes avant relance. Un échec avec preuve matérielle (secteurs illisibles, écritures non persistantes, firmware sans effet sans repli abouti) ou sur un disque déjà condamné par le SMART est terminal : l'interface n'offre plus « Relancer », le badge passe à **À DÉTRUIRE**. Le helper porte le verdict dans le rapport de job (`disposition`, `disposition_reasons`, `disposition_guidance`) ; l'interface le reporte dans l'attestation signée et le PDF.

Ordre des candidats : NVMe Sanitize (block, crypto), Format NVM (crypto, user data), Sanitize overwrite ; ATA SANITIZE (crypto scramble, block erase, overwrite HDD), SECURITY ERASE (enhanced, normal) ; écriture hôte. Chaque étape porte ses critères d'échec et sa spécification de relecture.

| Méthode | `nist-800-88r2` (seule politique depuis la 0.4.1) | `nist-800-88r1` (ancienne, jusqu'à la 0.4.0) |
|---------|-----------------|-----------------|
| NVMe / ATA SANITIZE | Purge | Purge |
| Format NVM crypto | Purge | Purge |
| Format NVM user data | Clear | Purge |
| SECURITY ERASE enhanced (SSD) | Clear | Purge |
| SECURITY ERASE normal ou enhanced (HDD) | Purge | Purge |
| SECURITY ERASE normal (SSD) | Clear | Clear |
| Écriture hôte | Clear, jamais Purge | Clear, jamais Purge |

La politique est `nist-800-88r2` (`impl Default for Policy`, `taxonomy.rs` ; `PolicyId::default()` du protocole) : l'application envoie toujours `helper_client::APP_POLICY` (Rev. 2), la même à l'analyse et à l'exécution, et n'offre aucun choix de révision. Le certificat imprime « NIST SP 800-88 Rev. 2 (nist-800-88r2) ». L'identifiant `nist-800-88r1` (`taxonomy::LEGACY_POLICY_ID`) ne sert plus qu'à relire les certificats et sessions antérieurs ; le helper l'accepte encore dans son protocole. Comme les candidats sont triés par niveau, la politique change aussi l'ordre du plan : sur un SSD, SANITIZE et Format NVM crypto passent devant SECURITY ERASE et Format NVM user data, qui sortent Clear (effet visible depuis la 0.4.1).

### 6.6 Flux d'effacement

```mermaid
flowchart LR
    scan[ScanDevice_verdict]
    confirm[Confirmation_operateur]
    canaries[Canaris]
    firmware[Commande_firmware]
    readback[Relecture_signatures]
    host[Ecriture_hote]
    log[Journaux]
    cert[Attestation_signee_PDF]

    scan --> confirm --> canaries --> firmware --> readback
    readback -->|echec| host --> readback
    readback -->|succes| log --> cert
```

Les commandes bloquantes (Format NVM, SECURITY ERASE UNIT) tournent sur un fil dédié avec une progression temporelle issue de la durée annoncée par le disque ; le sanitize est sondé toutes les 2 s ; l'écriture hôte publie octets, débit et ETA.

---

## 7. Interface utilisateur

### 7.1 Principes

Mono-fenêtre, flux atelier (détecter → sélectionner → effacer → certifier), avertissement permanent, retour visuel par carte, actions destructives confirmées, fil GTK jamais bloqué (chargements et invites sur fils dédiés), trois langues.

### 7.2 Zones

| Zone | Contenu |
|------|---------|
| Barre de titre | Titre, icône Réglages |
| Bandeaux | Avertissement d'irréversibilité ; avis « disque système non identifié » si nécessaire |
| Sélection | « Tout sélectionner », total |
| Cartes | Case, nom, bouton i, badge d'état, sous-titre, progression, Stop, vérification, Détails |
| Bandeau de lot | Lot en cours (identifiant, opérateur, nombre d'entrées), bouton Clôturer (ou Abandonner le lot) |
| Actions | Rafraîchir, TestDisk, Générer le PDF, Relancer les échoués, Déverrouiller, Marquer à détruire, Dégeler, Lancer la suppression sécurisée |

### 7.3 États d'une carte

Badges affichés : `INACTIF`, `ANALYSE…` (identification en cours), `EN ATTENTE`, `EN COURS`, `ARRÊT…`, `ARRÊTÉ`, `TERMINÉ`, `ÉCHEC`, `À DÉTRUIRE` (échec terminal ou disque marqué à détruire), `INDISPONIBLE` (protection), `VERROUILLÉ` (verrou ATA Security ; LOCKED en anglais, GESPERRT en allemand), `GELÉ` (effacement refusé parce que le disque est gelé ; FROZEN, EINGEFROREN). Avant l'effacement, un disque gelé n'a pas de badge propre : son sous-titre porte « gelé » (et « verrouillé » pour un verrou ATA), dans la langue de l'interface. Le terme technique « ATA Security LOCKED » des messages et les journaux (en français) ne changent pas. La vérification affiche OK / KO / non effectuée.

### 7.4 Identité visuelle

| Support | Asset |
|---------|-------|
| Application | `content/SecMet_logo.svg` (variante blanche) |
| Certificat | `crates/secmet-attest/resources/secmet_logo.jpg` (défaut) ou logo personnalisé |
| Lanceur | `content/SecMet_icon.svg` |

---

## 8. Modèle de données

### 8.1 Arborescence

```
~/.secmet_logs/
├── sessions/<SEC-AAAAMMJJ-XXXXXXXX>/
│   ├── journal.log                 # synthèse de session (fr)
│   ├── <disque>.log                # rapport d'étapes, validation, TestDisk
├── session_report_<date>.json      # rapport structuré
├── certificates/                   # clé (SECMET_DATA_DIR/logs) ; sur un poste, certificats d'avant la 0.5.2
├── lots/<LOT-ID>/                  # mode lot : lot ouvert (lot.json, journal.ndjson, certificates/, sessions/)
└── archive/<LOT-ID>/               # lots clôturés ou abandonnés
~/Documents/SecMet-Certificats/     # poste : dossier de sortie par défaut (Documents XDG, 0700) ou dossier choisi
├── <SEC-…>.pdf                     # une page par disque
├── <SEC-…>-<disque>.json           # attestation signée
└── <SEC-…>-lot.pdf / -lot.json     # format groupé
    <LOT-ID>/                       # livrables d'un lot clôturé (copie)
~/.config/secmet/                   # ou SECMET_DATA_DIR/config (clé live) ; ~/.secmet_logs devient SECMET_DATA_DIR/logs
├── settings.json                   # hdd_passes, language, pdf_logo, operator_name, check_updates, update_url, lots_enabled, certificates_output(_mount)
├── update-state.json               # dernière vérification des mises à jour, dernier latest.json valide
├── pdf-logo.jpg
├── attestation-key.hex (0600)      # graine Ed25519
├── attestation-key.pub
└── trusted-keys                    # clés acceptées par secmet-verify
/var/lib/secmet/ata-security/       # coffre des mots de passe SecMet (root) ; SECMET-DATA/vault/ sur le système de la clé (annexe M)
```

En mode clé (`SECMET_DATA_DIR`), la même arborescence vit sur `SECMET-DATA`, avec en plus `app/` (versions téléchargées), `vault/` et `logs/system/` (journaux de démarrage) : voir l'[Annexe M, §M.3](Annexe_M_cle_live_lots.md#m3-structure-de-la-clé).

### 8.2 Attestation signée

```json
{
  "alg": "Ed25519", "key_id": "…", "public_key": "…",
  "payload": {
    "version": 1, "certificate_id": "SEC-…-sdc", "session_id": "SEC-…",
    "issued_at": "…", "operator": "…", "software": "secmet 0.6.9",
    "disk": {"name","model","serial","firmware","media","transport","capacity","size_bytes"},
    "erasure": {"method_code","method_label","nist_level","policy","outcome","started_at","finished_at","duration_seconds","caveats","disposition","disposition_reasons"},
    "validation": {"kind","seed","samples","anomalies","evidence_sha256","residual_signatures","verify_status"},
    "bench": {"manufacturer","model","serial"},
    "report_sha256": "…"
  },
  "signature": "…"
}
```

La signature couvre la forme canonique du `payload`. Les listes (réserves, signatures) sont bornées à 8 éléments de 160 caractères avant signature pour que le QR reste lisible.

Les textes libres (`method_label`, `caveats`, `verify_status`, mentions « non disponible » / « inconnu ») sont rédigés dans la langue du PDF ; les champs vérifiables (`method_code`, `nist_level`, `outcome`, `evidence_sha256`, `seed`) n'en dépendent pas. Les libellés fixes du PDF viennent de `secmet-attest::lang`, les textes libres des tables `src/i18n/certificate.rs`.

### 8.3 Structures principales

| Structure | Crate / module | Rôle |
|-----------|----------------|------|
| `DiskEntry`, `ProtectionReport` | `secmet-device::sysfs`, `protection` | Inventaire et protections |
| `IdentifyDevice`, `IdentifyController`, `SanitizeStatus` | `secmet-device::ata`, `nvme` | Identité et capacités firmware |
| `TargetCapabilities`, `ErasePlan`, `PlannedStep` | `secmet-core::taxonomy`, `engine` | Entrée et sortie du moteur |
| `JobReport`, `StepReport`, `ValidationSummary` | `secmet-helper::runner` | Résultat d'exécution |
| `Disk`, `SessionReport`, `DiskOperationRecord`, `JobOutcomeRecord` | `secmet` | Modèle de l'interface et de la session |
| `Attestation`, `SignedAttestation` | `secmet-attest::model`, `sign` | Certificat |
| `Lot`, `LotState`, `MachineEntry`, `JournalLine` | `secmet::lot` | Lot persistant et journal chaîné |
| `LotManifest`, `ManifestEntry` | `secmet-attest::manifest` | Manifeste de lot signé |
| `LatestRelease`, `SumsSignature` | `secmet-attest::release` | Canal de publication signé |

---

## 9. Sécurité et privilèges

1. **Au lancement** : `pkexec secmet-helper serve` (un mot de passe) ; `auth_admin_keep` pour la session ; refus de démarrage sans `pkexec` setuid.
2. **Helper** : un seul client authentifié par jeton de démarrage ; jetons de disque à durée limitée ; refus de toute commande firmware sur un disque tenu par un job, quelle que soit la session ; refus du dé-frozen pendant un job ; arrêt différé ; options de test refusées sous pkexec ; répertoire du socket vérifié et jamais re-chmodé.
3. **Disques** : ouverture `O_EXCL | O_DIRECT | O_NOFOLLOW`, cohérence devnum, ré-identification, protections relues à l'ouverture, verrou `flock` exclusif tenu jusqu'à la fin du job (udev ne relit pas le disque), aucun autre détenteur dans `/proc/*/fd` (sondes udev et udisks attendues au plus 10 s, tout autre processus refusé), garde étendue aux namespaces frères sans refermer le descripteur, disque système refusé par l'interface et par le helper.
4. **Mots de passe ATA** : générés aléatoirement, conservés dans un coffre root le temps de l'effacement, levés ensuite ; jamais de contournement ; le mot de passe saisi pour `Unlock` est effacé de la mémoire après usage.
5. **Certificats** : clé de signature privée 0600, journaux et certificats 0700/0600, vérificateur strict sur la confiance des clés.
6. **AppImage** : installeur embarqué dans le binaire, extraction depuis le fichier AppImage par root (le montage FUSE est inaccessible à root), refus des liens symboliques, fichiers installés en root 0755/0644.

### 9.1 Limitations assumées

- **USB** : écriture hôte uniquement, catégorie Clear.
- **Frozen** : intervention requise (veille, hot-plug).
- **Commandes bloquantes** non interruptibles.
- **Racine non tracée** (média live, ZFS) : protection du disque système par verrou exclusif uniquement, signalée.
- **NVMe multi-espaces de noms** : seul l'espace ouvert est couvert par Format NVM sans FNA bit 1 ou par écriture hôte ; signalé dans le plan et le certificat. Plusieurs espaces de noms veut dire plusieurs **actifs** (Identify CNS 02h) ; NN, l'identifiant maximal, n'est repris que si la liste manque (depuis la 0.6.8, audit de logique M5 : bien des disques à un seul espace annoncent NN = 32 ou 128 et portaient la réserve à tort).
- **Zones cachées (HPA/DCO)** : SecMet n'envoie jamais lui-même de `SET MAX ADDRESS` : libata ne le suivrait pas (taille du noyau inchangée, et un disque dont la taille change sous lui peut être déconnecté à la prochaine revalidation). Le retrait de la HPA est fait par le noyau : au démarrage sur la clé (`libata.ignore_hpa=1`), ou au lancement de l'effacement sur un poste installé (`ignore_hpa` le temps de redécouvrir ce seul disque, voir EF-08b). Le retrait est volatil, mais l'effacement suit aussitôt ; un disque éteint ou débranché entre-temps retrouve sa HPA, que l'inspection du lancement détecte. Pendant les quelques secondes du retrait, un autre disque SATA détecté à chaud perdrait aussi sa HPA (même réglage du noyau) ; rien n'est écrit sur ses données. Un HPA verrouillé par le BIOS, un disque derrière un pont USB ou un contrôleur SAS, ou un DCO rendent le disque non certifiable, même si la commande firmware a pu couvrir la zone (le SK hynix SC210 du banc remet son HPA à zéro par ATA Security Erase, sans que SecMet puisse le vérifier). Un HPA seul qui n'a pas pu être retiré laisse le disque à relancer ; un DCO le condamne. Un disque qui refuse la mesure (pont USB, commande rejetée) porte la réserve « zones cachées non contrôlées ».
- **Identification** : une confusion entre deux disques non protégés reste un risque opérationnel, mitigé par l'affichage de la série et la confirmation.

---

## 10. Déploiement et maintenance

### 10.1 Construction

```bash
make build               # target/release/{secmet,secmet-helper,secmet-verify,secmet-release}
make deb                 # dist/secmet_<version>_amd64.deb (construction locale)
make rpm                 # dist/secmet-<version>-1.<distribution>.x86_64.rpm (Fedora)
make appimage            # dist/SecMet_<version>_x86_64.AppImage (conteneur Ubuntu 24.04)
make live                # image de la clé USB SecMet (conteneur privilégié) → dist/live/
make live-dist           # dist/secmet-key_<version>_x86_64.img.xz
make live-bundle         # dist/secmet-live_<version>_x86_64.tar
make key-writer-appimage # dist/secmet-key-writer_<version>_x86_64.AppImage
make key-writer-exe      # dist/secmet-key-writer_<version>_x86_64.exe (compilation croisée)
make consolidate-appimage # dist/secmet-consolidate_<version>_x86_64.AppImage
make consolidate-exe     # dist/secmet-consolidate_<version>_x86_64.exe (compilation croisée)
make release             # dist/release/<version>/ : paquets fumés en conteneurs, SHA256SUMS(.sig), latest.json signés (Annexe N)
```

Les fichiers publiés portent le nom de la distribution visée (`secmet_<version>.ubuntu24.04_amd64.deb`, `secmet_<version>.ubuntu22.04_amd64.deb`, `secmet-<version>-1.fc44.x86_64.rpm`, et en 0.4.1 `secmet-<version>-1.fc42.x86_64.rpm` pour la transition). Une release publie quatorze fichiers (paquets, AppImage, image et livrable de la clé, SecMet Clé USB pour Linux et Windows, binaires autonomes `secmet-verify` et `secmet-release`, `SHA256SUMS`, `SHA256SUMS.sig`, `latest.json`) ; voir l'[Annexe N](Annexe_N_mises_a_jour.md).

### 10.2 Dépendances du paquet `.deb`

| Type | Paquets |
|------|---------|
| **Depends** | `libgtk-4-1`, `pkexec` \| `policykit-1` (`policykit-1` n'existe plus dans Debian 13 ; `pkexec` existe dans Ubuntu 22.04 et 24.04, Debian 12 et 13) |
| **Recommends** | `testdisk`, `evince` \| `atril` \| `okular` |
| **Replaces / Conflicts** | `shred-graphique` |

### 10.3 Fichiers installés

| Chemin | Contenu |
|--------|---------|
| `/usr/bin/secmet`, `/usr/bin/secmet-helper`, `/usr/bin/secmet-verify`, `/usr/bin/secmet-release` | Binaires |
| `/usr/share/applications/secmet.desktop`, `/usr/share/icons/hicolor/scalable/apps/secmet.svg` | Lanceur |
| `/usr/share/polkit-1/actions/secmet.policy` | PolicyKit |
| `/usr/lib/secmet/bin/testdisk`, `/usr/lib/secmet/lib/` | TestDisk embarqué |
| `/usr/share/doc/secmet/` | Licences (`LICENSE`, `copyright`, `content-LICENSE`, avis tiers `THIRD_PARTY_LICENSES.txt`), conformité de TestDisk, `Fabriquer_sa_cle.md`, PDF d'exemple, `Annexes/` (index et annexes citées), copies `USER_GUIDE.md` et `GUIDE_DEPLOIEMENT_BANC.md` ; liste commune avec l'AppImage (`packaging/install-docs.sh`, annexe J §11) |

### 10.4 Développement

```bash
make deps ; make dev ; make run ; make test ; make verify-polkit
cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all
```

### 10.5 Évolutions envisageables

- Format NVM par NSID de diffusion sur contrôleurs multi-espaces de noms (après validation matérielle).
- Codes stables pour tous les messages du helper (traduction intégrale des détails d'erreur).
- Épinglage et empreinte des outils linuxdeploy téléchargés par la construction de l'AppImage.
- Supervision centralisée (hors périmètre actuel).
- Évolutions de la clé USB (chiffrement de la clé de signature par une phrase de passe, etc.) : voir l'[Annexe M](Annexe_M_cle_live_lots.md).

La clé USB SecMet, les lots persistants, les mises à jour signées avec installation depuis l'application et SecMet Clé USB sont réalisés (§2.1).

---

## F.A — Correspondance exigences / modules

| Exigence | Modules |
|----------|---------|
| EF-01 à EF-05 | `secmet-device::sysfs`, `protection`, `ata::identify`, `nvme::decode` ; `secmet-helper::identity` |
| EF-06 à EF-14 | `secmet-core::engine`, `canary` ; `secmet-helper::server`, `runner`, `disk_target`, `vault`, `recovery` ; `src/ui/erase.rs` |
| EF-15 à EF-21 | `src/certificate/`, `src/trace_log.rs`, `secmet-attest` (dont `lang`) |
| EF-22 à EF-26 | `src/migrate.rs`, `src/i18n/`, `src/settings.rs`, `src/pdf_logo.rs`, `src/logo.rs`, `src/ui/settings_ui.rs`, `src/ui/pdf_ui.rs` |
| EF-27, EF-28 | `src/update.rs`, `src/update_install.rs`, `src/ui/update_ui.rs`, `src/ui/settings_ui.rs`, `secmet-attest::release` |
| EF-29 à EF-31 | `src/lot.rs`, `src/ui/lot_ui.rs`, `secmet-attest::manifest` |
| EF-32 | `secmet-core::disposition`, `src/ui/erase.rs` |
| EF-33 | `src/paths.rs`, `src/clock.rs`, `src/ui/clock_ui.rs`, `src/key_cleanup.rs`, `secmet-helper::vault` |
| EF-34 | `crates/secmet-key-writer` (`gui`, `worker`, `gpt`, `image`, `release`) |
| EF-35 | `secmet-attest::consolidation`, `secmet-attest::pdf::grouped`, `crates/secmet-consolidate` (`gui`, `job`, `about`) |
| EF-36 | `secmet-attest::layout`, `src/lot.rs` (`Deliverable`, `copy_to_export`, `arrange_in_place`, `exported_manifest_present`), `src/ui/pdf_ui.rs` |
| ENF-01 à ENF-03 | `src/pkexec_gate.rs`, `secmet-helper::polkit`, `session`, `isolation`, `secmet.policy` |

## F.B — Glossaire technique

| Terme | Définition |
|-------|------------|
| **Canari** | Motif unique par bloc écrit avant une commande firmware ; sa survie prouve un effacement non effectué |
| **Plan** | Suite ordonnée d'étapes (méthode, niveau, critères d'échec, relecture) décidée par le moteur |
| **Jeton de disque** | Autorisation à durée limitée délivrée par le helper pour un disque identifié |
| **SATL** | Couche de traduction SCSI/ATA (libata, pont USB, HBA SAS) ; conditionne le CDB ATA PASS-THROUGH utilisé |
| **Frozen** | SECURITY FREEZE LOCK posé par le BIOS : commandes Security et parfois Sanitize refusées |
| **Attestation** | Charge utile du certificat, JSON canonique signé Ed25519 |
| **Lot** | Ensemble des machines (clé) ou des sessions de disques (poste) traitées sous un même identifiant, clôturé par un manifeste signé |
| **Clé de version** | Clé Ed25519 qui signe `SHA256SUMS` et `latest.json` d'une release ; distincte des clés d'attestation |

---

*Document rédigé à partir de l'état du dépôt SecMet v0.6.9 (décembre 2026).*
