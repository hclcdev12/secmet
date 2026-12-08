//! Lot persistant (Annexe M, §M.4) : un lot regroupe les machines traitées
//! successivement avec la même clé USB, d'un redémarrage à l'autre. Son
//! état vit sur le support de données, dans `lots/<LOT-ID>/` :
//!
//! - `lot.json` : instantané (statut, opérateur, entrées machine) ;
//! - `journal.ndjson` : journal chaîné, une ligne par événement, jamais
//!   réécrit ; chaque ligne porte l'empreinte de la précédente, supprimer
//!   ou modifier une ligne casse la chaîne ;
//! - `certificates/`, `sessions/` : certificats et journaux des machines.
//!
//! Toute écriture est forcée sur le support avant de continuer ; les
//! fichiers réécrits le sont par fichier temporaire puis renommage. Ce
//! module est pur (pas de GTK) et ne connaît ni le helper ni la session
//! d'effacement : l'interface l'appelle aux moments clés.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rand::Rng;
use secmet_attest::sign::SignedAttestation;
use secmet_attest::{canonical, export, layout, sha256_hex};
use serde::{Deserialize, Serialize};

/// Instantané du lot.
pub const LOT_FILE: &str = "lot.json";
/// Journal chaîné.
pub const JOURNAL_FILE: &str = "journal.ndjson";
/// Certificats (PDF et attestations) des machines du lot.
pub const CERTIFICATES_DIR: &str = "certificates";
/// Journaux de session des machines du lot.
pub const SESSIONS_DIR: &str = "sessions";
/// Préfixe des identifiants de lot (`L-AAAAMMJJ-XXXXXXXX`).
pub const LOT_ID_PREFIX: &str = "L";
/// Version du schéma de `lot.json` et du journal.
pub const SCHEMA_VERSION: u32 = 1;
/// Étiquettes de la partition d'export (exFAT limite à 11 caractères).
pub const EXPORT_LABELS: [&str; 2] = ["SECMET-EXP", "SECMET-EXPORT"];

static ACTIVE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Dossier du lot actif, publié par l'interface : journaux de session et
/// certificats y vont tant qu'il est défini (lisible depuis tout fil).
pub fn set_active_dir(dir: Option<PathBuf>) {
    *ACTIVE_DIR.lock().unwrap_or_else(|e| e.into_inner()) = dir;
}

/// Dossier du lot actif, s'il y en a un.
pub fn active_dir() -> Option<PathBuf> {
    ACTIVE_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Montages du système : (périphérique résolu, point de montage), pour les
/// sources qui sont des périphériques `/dev/…`.
fn block_mounts() -> Vec<(PathBuf, PathBuf)> {
    let Ok(text) = fs::read_to_string("/proc/self/mounts") else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let source = fields.next()?;
            let target = fields.next()?;
            if !source.starts_with("/dev/") {
                return None;
            }
            let device = fs::canonicalize(source).ok()?;
            Some((device, PathBuf::from(target.replace("\\040", " "))))
        })
        .collect()
}

/// Disque qui porte le périphérique `device` (`/dev/sdc3` → `sdc`,
/// `/dev/nvme0n1p3` → `nvme0n1`), lu dans sysfs.
fn disk_of(device: &Path) -> Option<String> {
    let name = device.file_name()?.to_str()?;
    let link = fs::read_link(Path::new("/sys/class/block").join(name)).ok()?;
    let parent = link.parent()?.file_name()?.to_str()?;
    Some(if parent == "block" { name } else { parent }.to_string())
}

/// Le périphérique porte-t-il l'une des étiquettes [`EXPORT_LABELS`] ?
fn is_export_label(device: &Path) -> bool {
    EXPORT_LABELS.iter().any(|l| {
        fs::canonicalize(Path::new("/dev/disk/by-label").join(l)).is_ok_and(|d| d == device)
    })
}

/// Parmi `mounts`, la partition d'export montée **sur le même disque** que
/// les données (`data_dir`) : une autre clé SecMet branchée porte aussi une
/// partition `SECMET-EXP`, et les livrables ne doivent pas y partir (audit
/// du 2026-12-01). Le montage le plus long qui contient `data_dir` donne
/// le périphérique des données.
fn export_beside(
    mounts: &[(PathBuf, PathBuf)],
    data_dir: &Path,
    disk: impl Fn(&Path) -> Option<String>,
    is_export: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let (data_device, _) = mounts
        .iter()
        .filter(|(_, target)| data_dir.starts_with(target))
        .max_by_key(|(_, target)| target.as_os_str().len())?;
    let data_disk = disk(data_device)?;
    mounts
        .iter()
        .find(|(device, _)| is_export(device) && disk(device).as_deref() == Some(&data_disk))
        .map(|(_, target)| target.clone())
}

/// Partition d'export quand l'application tourne depuis la clé (dossier
/// de données dédié), sinon `None` : sur un poste installé, une clé SecMet
/// branchée n'est qu'un disque parmi d'autres. Seule compte la partition
/// d'export du disque qui porte les données ([`export_beside`]).
pub fn export_mount_on_key() -> Option<PathBuf> {
    if !crate::paths::dedicated_data_dir() {
        return None;
    }
    let data_dir = fs::canonicalize(crate::paths::lots_dir()).ok()?;
    export_beside(&block_mounts(), &data_dir, disk_of, is_export_label)
}

/// Un livrable : fichier source et nom sous lequel il est remis (le PDF
/// d'une machine porte le numéro de série du portable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deliverable {
    /// Fichier à copier.
    pub src: PathBuf,
    /// Nom remis ; son type choisit le dossier ([`layout::subdir_for`]).
    pub name: String,
}

impl Deliverable {
    /// Remis sous son propre nom.
    pub fn file(src: PathBuf) -> Self {
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Deliverable { src, name }
    }

    /// PDF unique d'une session : avec le numéro de série de la machine si
    /// `machine_serial` est donné (portable sur la clé live), sinon sous
    /// son nom.
    pub fn session_pdf(src: PathBuf, machine_serial: Option<&str>) -> Self {
        let mut d = Deliverable::file(src);
        if let Some(serial) = machine_serial {
            d.name = layout::with_machine_serial(&d.name, serial);
        }
        d
    }
}

/// Copie `files` (ceux qui existent) dans `<mount>/<name>/`, rangés par
/// type : `groupe/` (PDF groupé), `certificats/` (PDF uniques), `preuves/`
/// (JSON signés et clé publique) ([`layout`]). Rend le dossier cible. Rien
/// n'est supprimé : un fichier de même nom est remplacé, les autres restent.
pub fn copy_to_export(mount: &Path, name: &str, files: &[Deliverable]) -> Result<PathBuf, String> {
    let target = mount.join(name);
    for d in files
        .iter()
        .filter(|d| d.src.is_file() && !d.name.is_empty())
    {
        let dest = target.join(layout::place(&d.name));
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{} : {e}", parent.display()))?;
        }
        fs::copy(&d.src, &dest).map_err(|e| format!("{} : {e}", d.src.display()))?;
    }
    Ok(target)
}

/// Le lot `id` est déjà livré dans `<mount>/<id>/` : son manifeste y est,
/// dans `preuves/` ou à plat (livrables d'avant ce rangement).
pub fn exported_manifest_present(mount: &Path, id: &str) -> bool {
    let name = format!("{id}-manifest.json");
    let dir = mount.join(id);
    dir.join(layout::PROOFS_DIR).join(&name).is_file() || dir.join(&name).is_file()
}

/// Rend `files`, écrits dans `dir`, rangés dans ses sous-dossiers
/// `groupe/`, `certificats/`, `preuves/` (certificats hors lot sur un
/// poste). Rend leurs nouveaux chemins, dans le même ordre.
pub fn arrange_in_place(dir: &Path, files: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut moved = Vec::with_capacity(files.len());
    for src in files {
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            moved.push(src.clone());
            continue;
        };
        let dest = dir.join(layout::place(&name));
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{} : {e}", parent.display()))?;
        }
        fs::rename(src, &dest).map_err(|e| format!("{} : {e}", src.display()))?;
        moved.push(dest);
    }
    Ok(moved)
}

/// Livrables d'un lot clôturé, tels que la clôture les copie : PDF groupé,
/// JSON du lot, attestation et PDF de session de chaque certificat du
/// manifeste (les entrées remplacées restent dans l'archive), manifeste,
/// clé publique. Sur la clé live (lot de machines), le PDF de chaque
/// machine porte le numéro de série du portable.
pub fn deliverables(lot: &Lot) -> Result<Vec<Deliverable>, String> {
    let dir = lot.certificates_dir();
    let id = lot.id();
    let with_serial = lot.state.scope == LotScope::Machines;
    let mut files = vec![
        Deliverable::file(dir.join(format!("{id}-lot.pdf"))),
        Deliverable::file(dir.join(format!("{id}.json"))),
    ];
    let mut sessions = std::collections::HashSet::new();
    for r in lot.certificates() {
        let path = dir.join(&r.file);
        let text = fs::read_to_string(&path).map_err(|e| format!("{} : {e}", path.display()))?;
        let envelope: SignedAttestation =
            serde_json::from_str(&text).map_err(|e| format!("{} : {e}", path.display()))?;
        files.push(Deliverable::file(path));
        let p = &envelope.payload;
        if sessions.insert(p.session_id.clone()) {
            files.push(Deliverable::session_pdf(
                dir.join(format!("{}.pdf", export::safe_filename(&p.session_id))),
                with_serial.then_some(p.bench.serial.as_str()),
            ));
        }
    }
    files.push(Deliverable::file(lot.manifest_path()));
    files.extend(
        public_key_files(lot.dir())
            .into_iter()
            .map(Deliverable::file),
    );
    Ok(files)
}

/// Préfixe du fichier de clé publique joint aux livrables d'un lot.
pub const PUBLIC_KEY_FILE_PREFIX: &str = "cle-publique-secmet-";

/// Nom du fichier de clé publique joint aux livrables d'un lot :
/// `cle-publique-secmet-<key_id>.pub`.
pub fn public_key_file_name(key_id: &str) -> String {
    format!("{PUBLIC_KEY_FILE_PREFIX}{key_id}.pub")
}

/// Clé publique de signature des certificats, telle que le client
/// l'inscrit dans sa liste de confiance (`trusted-keys`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKeyInfo {
    /// Identifiant court imprimé sur les certificats (16 hex).
    pub key_id: String,
    /// Clé publique Ed25519 (64 hex, minuscules).
    pub public_key: String,
}

impl PublicKeyInfo {
    /// Depuis la clé publique en hexadécimal ; `None` si elle n'a pas
    /// 32 octets.
    pub fn from_hex(text: &str) -> Option<Self> {
        let bytes: [u8; 32] = secmet_attest::unhex(text.trim())?.try_into().ok()?;
        Some(Self {
            key_id: secmet_attest::sign::key_id_of(&bytes),
            public_key: secmet_attest::hex(&bytes),
        })
    }
}

/// Lit la clé publique de `path` (`attestation-key.pub`) sans rien créer :
/// `Ok(None)` si le fichier n'existe pas encore.
pub fn read_public_key(path: &Path) -> Result<Option<PublicKeyInfo>, String> {
    match fs::read_to_string(path) {
        Ok(text) => PublicKeyInfo::from_hex(&text)
            .map(Some)
            .ok_or_else(|| format!("{} : clé publique illisible", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{} : {e}", path.display())),
    }
}

/// Écrit dans `dir` le fichier de clé publique des livrables d'un lot,
/// au même contenu que `attestation-key.pub` (la clé en hexadécimal et un
/// saut de ligne). Rend son chemin.
pub fn write_public_key_file(dir: &Path, key: &PublicKeyInfo) -> Result<PathBuf, String> {
    let path = dir.join(public_key_file_name(&key.key_id));
    write_atomic_sync(&path, format!("{}\n", key.public_key).as_bytes())?;
    Ok(path)
}

/// Fichiers de clé publique présents dans `dir` (lots clôturés depuis la
/// 0.4.1 ; aucun pour les plus anciens).
pub fn public_key_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .filter(|p| {
                    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.starts_with(PUBLIC_KEY_FILE_PREFIX) && n.ends_with(".pub")
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Bilan d'une recopie des lots archivés sur la partition d'export.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ExportSync {
    /// Lots copiés cette fois.
    pub copied: Vec<String>,
    /// Lots déjà présents (manifeste trouvé dans l'export), laissés tels quels.
    pub present: Vec<String>,
    /// Lots en erreur : `(identifiant, cause)`.
    pub errors: Vec<(String, String)>,
}

/// Recopie sur `mount` les lots clôturés de `archive_root` dont le
/// manifeste manque dans l'export (`only` : un seul lot, recopié même s'il
/// est déjà présent). Les lots abandonnés n'ont pas de livrable.
pub fn export_archived(archive_root: &Path, mount: &Path, only: Option<&str>) -> ExportSync {
    let mut sync = ExportSync::default();
    let Ok(entries) = fs::read_dir(archive_root) else {
        return sync;
    };
    let mut lots: Vec<Lot> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join(LOT_FILE).is_file())
        .filter_map(|e| Lot::load(&e.path()).ok())
        .filter(|lot| lot.state.status == LotStatus::Closed)
        .filter(|lot| only.is_none_or(|id| id == lot.id()))
        .collect();
    lots.sort_by(|a, b| a.state.id.cmp(&b.state.id));
    for lot in lots {
        let id = lot.id().to_string();
        if only.is_none() && exported_manifest_present(mount, &id) {
            sync.present.push(id);
            continue;
        }
        match deliverables(&lot).and_then(|files| copy_to_export(mount, &id, &files)) {
            Ok(_) => sync.copied.push(id),
            Err(e) => sync.errors.push((id, e)),
        }
    }
    sync
}

/// Statut du lot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LotStatus {
    /// Des machines peuvent encore y être ajoutées.
    Open,
    /// Clôturé : PDF groupé et manifeste produits, plus aucune écriture.
    Closed,
    /// Abandonné sans aucun certificat : archivé tel quel, avec son
    /// journal, sans certificat groupé ni manifeste.
    Abandoned,
}

/// Machine traitée (DMI lu par le helper sur le poste où tourne SecMet).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineIdentity {
    /// Constructeur.
    #[serde(default)]
    pub manufacturer: String,
    /// Modèle.
    #[serde(default)]
    pub model: String,
    /// Numéro de série ; vide si le DMI n'en donne pas.
    #[serde(default)]
    pub serial: String,
    /// Nom d'hôte, à titre indicatif.
    #[serde(default)]
    pub hostname: String,
}

/// Disque d'une machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskIdentity {
    /// Nœud (`sda`, `nvme0n1`).
    pub name: String,
    /// Modèle.
    #[serde(default)]
    pub model: String,
    /// Numéro de série ; vide si inconnu.
    #[serde(default)]
    pub serial: String,
    /// Taille en octets.
    #[serde(default)]
    pub size_bytes: Option<u64>,
}

/// Portée d'un lot : ce que compte une entrée et ce qui fait doublon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LotScope {
    /// Clé live : une entrée par machine (série DMI) ; doublon = même
    /// machine ou mêmes disques.
    #[default]
    Machines,
    /// Poste installé (banc) : une entrée par session de disques ; la
    /// machine est toujours le poste, doublon = mêmes disques seulement.
    Disks,
}

/// Statut d'une entrée machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryStatus {
    /// Effacement lancé, pas encore conclu.
    InProgress,
    /// Tous les disques traités avec succès, certificat produit.
    Finished,
    /// Au moins un échec ; certificat produit (en échec) ou non.
    Failed,
    /// Trouvée « en cours » au démarrage suivant : coupure ou plantage.
    Interrupted,
    /// Remplacée par une entrée plus récente de la même machine.
    Replaced,
}

/// Certificat produit pour une machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertificateRef {
    /// `certificate_id` de l'attestation.
    pub certificate_id: String,
    /// Fichier JSON signé, relatif à `certificates/`.
    pub file: String,
    /// Empreinte SHA-256 de l'enveloppe (JSON canonique).
    pub sha256: String,
}

/// Une machine du lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineEntry {
    /// Numéro d'entrée, croissant dans le lot.
    pub id: u32,
    /// Machine.
    pub machine: MachineIdentity,
    /// Disques traités.
    pub disks: Vec<DiskIdentity>,
    /// Session d'effacement SecMet (`SEC-…`).
    pub session_id: String,
    /// Début.
    pub started_at: String,
    /// Fin, si conclue.
    #[serde(default)]
    pub finished_at: Option<String>,
    /// Statut.
    pub status: EntryStatus,
    /// Certificats produits.
    #[serde(default)]
    pub certificates: Vec<CertificateRef>,
    /// Entrée qui remplace celle-ci.
    #[serde(default)]
    pub replaced_by: Option<u32>,
}

/// Contenu de `lot.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LotState {
    /// Version du schéma.
    pub version: u32,
    /// `L-AAAAMMJJ-XXXXXXXX`.
    pub id: String,
    /// Opérateur ayant ouvert le lot.
    pub operator: String,
    /// Référence client, libre.
    #[serde(default)]
    pub reference: String,
    /// Logiciel à l'ouverture.
    pub software: String,
    /// Ouverture.
    pub opened_at: String,
    /// Clôture.
    #[serde(default)]
    pub closed_at: Option<String>,
    /// Statut.
    pub status: LotStatus,
    /// Portée (machines ou disques) ; lots anciens : machines.
    #[serde(default)]
    pub scope: LotScope,
    /// Machines, dans l'ordre.
    #[serde(default)]
    pub entries: Vec<MachineEntry>,
    /// Prochain numéro d'entrée.
    pub next_entry_id: u32,
    /// Dernière ligne du journal reflétée par cet état. Chaque opération
    /// écrit le journal puis `lot.json` : si la seconde écriture échoue
    /// (partition pleine, coupure), la reprise rejoue les lignes en retard
    /// (audit de logique du 2026-12-08, M1). Absent : lot d'une version
    /// antérieure, rien n'est rejoué.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub journal_seq: Option<u64>,
}

/// Événement du journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// Ouverture du lot.
    LotOpened {
        /// Opérateur.
        operator: String,
        /// Référence client.
        reference: String,
        /// Logiciel.
        software: String,
        /// Portée du lot ; absente dans les journaux anciens (machines).
        #[serde(default)]
        scope: LotScope,
    },
    /// Effacement lancé sur une machine.
    MachineStarted {
        /// Numéro d'entrée.
        entry: u32,
        /// Machine.
        machine: MachineIdentity,
        /// Disques.
        disks: Vec<DiskIdentity>,
        /// Session.
        session_id: String,
    },
    /// Machine conclue.
    MachineFinished {
        /// Numéro d'entrée.
        entry: u32,
        /// `finished` ou `failed`.
        status: EntryStatus,
        /// Certificats.
        certificates: Vec<CertificateRef>,
    },
    /// Entrée trouvée « en cours » au démarrage suivant.
    MachineInterrupted {
        /// Numéro d'entrée.
        entry: u32,
    },
    /// Certificat régénéré après son enregistrement (même machine, même
    /// clé de signature) : nouvelle empreinte prise en compte à la clôture.
    CertificateUpdated {
        /// Numéro d'entrée.
        entry: u32,
        /// `certificate_id` concerné.
        certificate_id: String,
        /// Empreinte enregistrée auparavant.
        previous_sha256: String,
        /// Empreinte du fichier actuel (`sha256` est pris par la ligne).
        certificate_sha256: String,
    },
    /// Entrée remplacée par une plus récente.
    MachineReplaced {
        /// Entrée remplacée.
        entry: u32,
        /// Entrée qui la remplace.
        by: u32,
    },
    /// Clôture.
    LotClosed {
        /// Certificats listés au manifeste.
        certificates: u32,
        /// Empreinte SHA-256 du manifeste signé.
        manifest_sha256: String,
    },
    /// Abandon : aucun certificat, aucun livrable ; le lot est archivé
    /// tel quel avec ses entrées en échec ou interrompues.
    LotAbandoned {
        /// Entrées (hors remplacées) présentes au moment de l'abandon.
        entries: u32,
    },
    /// Dernière ligne du journal incomplète (coupure pendant son écriture)
    /// retirée à la reprise. L'état du lot ne l'avait jamais prise en
    /// compte : `lot.json` n'est écrit qu'après une ligne complète.
    JournalRepaired {
        /// Octets retirés.
        discarded_bytes: u64,
        /// SHA-256 des octets retirés (trace).
        discarded_sha256: String,
    },
}

/// Une ligne du journal. `sha256` couvre `seq`, `at`, `prev` et l'événement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalLine {
    /// Numéro de ligne, à partir de 1.
    pub seq: u64,
    /// Horodatage local.
    pub at: String,
    /// Empreinte de la ligne précédente (64 zéros pour la première).
    pub prev: String,
    /// Événement.
    #[serde(flatten)]
    pub event: Event,
    /// Empreinte de cette ligne.
    pub sha256: String,
}

impl JournalLine {
    /// Empreinte attendue : SHA-256 du JSON canonique sans `sha256`.
    pub fn compute_sha256(&self) -> Result<String, String> {
        let mut value = serde_json::to_value(self).map_err(|e| e.to_string())?;
        if let Some(obj) = value.as_object_mut() {
            obj.remove("sha256");
        }
        Ok(sha256_hex(canonical::to_string(&value).as_bytes()))
    }
}

const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn now_stamp() -> String {
    crate::clock::stamp()
}

/// Identifiant de la forme `L-AAAAMMJJ-XXXXXXXX` (`XXXX` jusqu'à la 0.6.7 ;
/// chiffres, majuscules) :
/// celle de [`new_lot_id`].
pub fn is_valid_lot_id(id: &str) -> bool {
    let Some(rest) = id
        .strip_prefix(LOT_ID_PREFIX)
        .and_then(|r| r.strip_prefix('-'))
    else {
        return false;
    };
    let Some((date, suffix)) = rest.split_once('-') else {
        return false;
    };
    date.len() == 8
        && date.bytes().all(|b| b.is_ascii_digit())
        // 4 caractères jusqu'à la 0.6.7, 8 depuis (audit de sécurité M4).
        && matches!(suffix.len(), 4 | ID_SUFFIX_LEN)
        && suffix
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Nom de fichier simple, sans dossier : ni séparateur, ni `.`/`..`, ni NUL.
fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// Statut du lot lu comme `secmet-app-update` le lit : première ligne
/// `  "status": "<x>"` (champ du lot, indenté de deux espaces), virgule
/// finale tolérée. Même règle des deux côtés : un lot que le script compte
/// comme ouvert est signalé par SecMet.
fn script_status(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.strip_prefix("  \"status\": \"")?;
        let rest = rest.strip_suffix(',').unwrap_or(rest);
        let value = rest.strip_suffix('"')?;
        value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'_')
            .then(|| value.to_string())
    })
}

/// Les champs de `lot.json` qui servent à former des chemins (identifiant :
/// dossier du lot, d'archive et d'export ; fichiers des certificats) ont la
/// forme que SecMet leur donne : un `lot.json` modifié ne peut pas faire
/// lire ou écrire hors du lot (audit du 2026-12-01).
fn check_paths(state: &LotState, dir: &Path) -> Result<(), String> {
    if !is_valid_lot_id(&state.id) {
        return Err(format!("identifiant de lot invalide « {} »", state.id));
    }
    if dir.file_name().and_then(|n| n.to_str()) != Some(state.id.as_str()) {
        return Err(format!(
            "le lot {} n'est pas dans son dossier ({})",
            state.id,
            dir.display()
        ));
    }
    for r in state.entries.iter().flat_map(|e| &e.certificates) {
        if !is_plain_file_name(&r.file) {
            return Err(format!("nom de certificat invalide « {} »", r.file));
        }
    }
    Ok(())
}

/// Longueur du suffixe aléatoire des identifiants de lot et de certificat
/// (majuscules et chiffres, environ 41 bits). 4 jusqu'à la 0.6.7 : une
/// chance sur trois d'une collision pour 1 000 sessions d'un même jour
/// (audit de sécurité du 2026-12-07, M4).
pub const ID_SUFFIX_LEN: usize = 8;

/// Suffixe aléatoire de [`ID_SUFFIX_LEN`] majuscules et chiffres, tirés
/// uniformément.
pub fn random_id_suffix() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut rng = rand::thread_rng();
    (0..ID_SUFFIX_LEN)
        .map(|_| char::from(ALPHABET[rng.gen_range(0..ALPHABET.len())]))
        .collect()
}

/// Nouvel identifiant `L-AAAAMMJJ-XXXXXXXX`.
pub fn new_lot_id() -> String {
    format!(
        "{LOT_ID_PREFIX}-{}-{}",
        crate::clock::now().format("%Y%m%d"),
        random_id_suffix()
    )
}

fn create_private_dir(path: &Path) -> Result<(), String> {
    match fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
    {
        Ok(()) | Err(_) if path.is_dir() => Ok(()),
        Err(e) => Err(format!("{} : {e}", path.display())),
        Ok(()) => Ok(()),
    }
}

fn fsync_dir(dir: &Path) -> Result<(), String> {
    File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| format!("fsync {} : {e}", dir.display()))
}

/// Écriture sûre : fichier temporaire `0600`, `fsync`, renommage, `fsync`
/// du dossier. Le fichier final est soit absent, soit complet.
pub fn write_atomic_sync(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or_else(|| format!("{} : pas de dossier", path.display()))?;
    let tmp = path.with_extension("tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("{} : {e}", tmp.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("{} : {e}", tmp.display()))?;
    drop(file);
    fs::rename(&tmp, path).map_err(|e| format!("{} : {e}", path.display()))?;
    fsync_dir(dir)
}

/// Un lot ouvert ou clôturé, avec son dossier.
#[derive(Debug, Clone)]
pub struct Lot {
    dir: PathBuf,
    state: LotState,
}

impl Lot {
    /// Ouvre un nouveau lot sous `root` (`lots/`).
    pub fn open(
        root: &Path,
        operator: &str,
        reference: &str,
        software: &str,
        scope: LotScope,
    ) -> Result<Lot, String> {
        let operator = operator.trim();
        if operator.is_empty() {
            return Err("Nom de l'opérateur requis".into());
        }
        let id = new_lot_id();
        let dir = root.join(&id);
        if dir.exists() {
            return Err(format!("{} existe déjà", dir.display()));
        }
        create_private_dir(&dir.join(CERTIFICATES_DIR))?;
        create_private_dir(&dir.join(SESSIONS_DIR))?;
        let state = LotState {
            version: SCHEMA_VERSION,
            id,
            operator: operator.to_string(),
            reference: reference.trim().to_string(),
            software: software.to_string(),
            opened_at: now_stamp(),
            closed_at: None,
            status: LotStatus::Open,
            scope,
            entries: Vec::new(),
            next_entry_id: 1,
            journal_seq: None,
        };
        let mut lot = Lot { dir, state };
        let line = lot.append(Event::LotOpened {
            operator: lot.state.operator.clone(),
            reference: lot.state.reference.clone(),
            software: software.to_string(),
            scope,
        })?;
        lot.state.journal_seq = Some(line.seq);
        lot.save()?;
        Ok(lot)
    }

    /// Charge le lot du dossier `dir`.
    pub fn load(dir: &Path) -> Result<Lot, String> {
        let path = dir.join(LOT_FILE);
        let text = fs::read_to_string(&path).map_err(|e| format!("{} : {e}", path.display()))?;
        let state: LotState =
            serde_json::from_str(&text).map_err(|e| format!("{} : {e}", path.display()))?;
        if state.version != SCHEMA_VERSION {
            return Err(format!(
                "{} : version {} non supportée",
                path.display(),
                state.version
            ));
        }
        check_paths(&state, dir).map_err(|e| format!("{} : {e}", path.display()))?;
        Ok(Lot {
            dir: dir.to_path_buf(),
            state,
        })
    }

    /// Le lot ouvert sous `root`, s'il y en a un. Plusieurs lots ouverts
    /// (ne devrait pas arriver) : le plus récent, les autres sont signalés.
    pub fn find_open(root: &Path) -> Result<Option<Lot>, String> {
        let Ok(entries) = fs::read_dir(root) else {
            return Ok(None);
        };
        let mut open: Vec<Lot> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join(LOT_FILE).is_file())
            .filter_map(|e| Lot::load(&e.path()).ok())
            .filter(|lot| lot.state.status == LotStatus::Open)
            .collect();
        open.sort_by(|a, b| a.state.opened_at.cmp(&b.state.opened_at));
        if open.len() > 1 {
            eprintln!(
                "{} lots ouverts sous {} : le plus récent est repris",
                open.len(),
                root.display()
            );
        }
        Ok(open.pop())
    }

    /// Dossiers de `root` dont le `lot.json` ne se charge pas et ne se dit
    /// pas clôturé ni abandonné, avec l'erreur. `find_open` les ignore, mais
    /// au démarrage de la clé `secmet-app-update` les compte comme ouverts
    /// sous une version inconnue et ne déploie plus rien (audit de logique
    /// du 2026-12-08, L7) : l'opérateur doit les voir, et pouvoir les
    /// mettre de côté.
    pub fn unreadable_open(root: &Path) -> Vec<(PathBuf, String)> {
        let Ok(entries) = fs::read_dir(root) else {
            return Vec::new();
        };
        let mut found: Vec<(PathBuf, String)> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter_map(|dir| {
                let file = dir.join(LOT_FILE);
                // Jamais suivi ni lu s'il n'est pas un fichier ordinaire (lien,
                // tube) : le script le compte comme ouvert, sous une version
                // inconnue.
                let meta = fs::symlink_metadata(&file).ok()?;
                if !meta.file_type().is_file() {
                    return Some((dir, format!("{LOT_FILE} n'est pas un fichier ordinaire")));
                }
                let error = Lot::load(&dir).err()?;
                let mut text = String::new();
                let _ = File::open(&file).and_then(|f| f.take(1 << 20).read_to_string(&mut text));
                match script_status(&text).as_deref() {
                    Some("closed" | "abandoned") => None,
                    _ => Some((dir, error)),
                }
            })
            .collect();
        found.sort();
        found
    }

    /// Identifiant.
    pub fn id(&self) -> &str {
        &self.state.id
    }

    /// État courant.
    pub fn state(&self) -> &LotState {
        &self.state
    }

    /// Dossier du lot.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Dossier des certificats.
    pub fn certificates_dir(&self) -> PathBuf {
        self.dir.join(CERTIFICATES_DIR)
    }

    /// Manifeste signé (`<LOT-ID>-manifest.json`), écrit à la clôture.
    pub fn manifest_path(&self) -> PathBuf {
        self.dir.join(format!("{}-manifest.json", self.state.id))
    }

    /// Dossier des journaux de session.
    pub fn sessions_dir(&self) -> PathBuf {
        self.dir.join(SESSIONS_DIR)
    }

    /// Entrées qui comptent (ni remplacées) ; machines distinctes par
    /// numéro de série, ou par entrée si la série est vide.
    /// Disques distincts (numéros de série ; sans série, chacun compte).
    pub fn disks_count(&self) -> u32 {
        let mut serials = std::collections::HashSet::new();
        let mut count = 0u32;
        for d in self
            .state
            .entries
            .iter()
            .filter(|e| e.status != EntryStatus::Replaced)
            .flat_map(|e| e.disks.iter())
        {
            if d.serial.is_empty() || serials.insert(d.serial.clone()) {
                count += 1;
            }
        }
        count
    }

    /// Unités comptées selon la portée : machines ou disques.
    pub fn units_count(&self) -> u32 {
        match self.state.scope {
            LotScope::Machines => self.machines_count(),
            LotScope::Disks => self.disks_count(),
        }
    }

    /// Machines distinctes, même règle que le PDF du lot et le
    /// regroupement : série exploitable, sinon une machine par session
    /// (une valeur d'usine comme « To Be Filled By O.E.M. » n'identifie
    /// rien).
    pub fn machines_count(&self) -> u32 {
        let count = secmet_attest::consolidation::count_machines(
            self.state
                .entries
                .iter()
                .filter(|e| e.status != EntryStatus::Replaced)
                .map(|e| (e.machine.serial.as_str(), e.session_id.as_str())),
        );
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    /// Entrée précédente de la même machine (même série DMI exploitable,
    /// ou mêmes numéros de série de disques), non remplacée. Une série vide
    /// ou d'usine (« To Be Filled By O.E.M. », « Default string »…)
    /// n'identifie aucune machine : deux cartes qui l'annoncent ne sont pas
    /// la même.
    pub fn find_previous(
        &self,
        machine: &MachineIdentity,
        disks: &[DiskIdentity],
    ) -> Option<&MachineEntry> {
        use secmet_attest::consolidation::usable_serial;
        let disk_serials: Vec<&str> = disks
            .iter()
            .filter_map(|d| usable_serial(&d.serial))
            .collect();
        let machine_serial = usable_serial(&machine.serial);
        self.state.entries.iter().rev().find(|e| {
            if e.status == EntryStatus::Replaced {
                return false;
            }
            let same_machine = machine_serial.is_some_and(|serial| {
                usable_serial(&e.machine.serial)
                    .is_some_and(|other| other.eq_ignore_ascii_case(serial))
            });
            let same_disks = !disk_serials.is_empty()
                && disk_serials
                    .iter()
                    .all(|s| e.disks.iter().any(|d| d.serial == *s));
            match self.state.scope {
                LotScope::Machines => same_machine || same_disks,
                // Sur un banc, la machine est toujours la même : seuls les
                // disques comptent.
                LotScope::Disks => same_disks,
            }
        })
    }

    fn ensure_open(&self) -> Result<(), String> {
        if self.state.status != LotStatus::Open {
            return Err(format!("Lot {} clôturé", self.state.id));
        }
        Ok(())
    }

    /// Enregistre le lancement d'un effacement sur une machine.
    pub fn start_machine(
        &mut self,
        machine: MachineIdentity,
        disks: Vec<DiskIdentity>,
        session_id: &str,
    ) -> Result<u32, String> {
        self.ensure_open()?;
        let id = self.state.next_entry_id;
        self.record(Event::MachineStarted {
            entry: id,
            machine,
            disks,
            session_id: session_id.to_string(),
        })?;
        Ok(id)
    }

    /// Marque `old` comme remplacée par `by`.
    pub fn replace(&mut self, old: u32, by: u32) -> Result<(), String> {
        self.ensure_open()?;
        self.entry(old)?;
        self.record(Event::MachineReplaced { entry: old, by })
    }

    /// Conclut une machine (`Finished` ou `Failed`) avec ses certificats.
    pub fn finish_machine(
        &mut self,
        id: u32,
        status: EntryStatus,
        certificates: Vec<CertificateRef>,
    ) -> Result<(), String> {
        self.ensure_open()?;
        if !matches!(status, EntryStatus::Finished | EntryStatus::Failed) {
            return Err("statut de fin attendu : finished ou failed".into());
        }
        self.entry(id)?;
        self.record(Event::MachineFinished {
            entry: id,
            status,
            certificates,
        })
    }

    /// Remplace l'empreinte d'un certificat régénéré après enregistrement
    /// (l'appelant a vérifié signature et identité). Journalisé.
    pub fn update_certificate(
        &mut self,
        id: u32,
        certificate_id: &str,
        sha256: &str,
    ) -> Result<(), String> {
        self.ensure_open()?;
        let previous_sha256 = self
            .entry(id)?
            .certificates
            .iter()
            .find(|c| c.certificate_id == certificate_id)
            .ok_or_else(|| format!("certificat {certificate_id} inconnu de l'entrée {id}"))?
            .sha256
            .clone();
        if previous_sha256 == sha256 {
            return Ok(());
        }
        self.record(Event::CertificateUpdated {
            entry: id,
            certificate_id: certificate_id.to_string(),
            previous_sha256,
            certificate_sha256: sha256.to_string(),
        })
    }

    /// Au démarrage : les entrées restées « en cours » passent à
    /// « interrompue ». Retourne leurs numéros.
    pub fn mark_interrupted(&mut self) -> Result<Vec<u32>, String> {
        let ids: Vec<u32> = self
            .state
            .entries
            .iter()
            .filter(|e| e.status == EntryStatus::InProgress)
            .map(|e| e.id)
            .collect();
        if ids.is_empty() {
            return Ok(ids);
        }
        self.ensure_open()?;
        for id in &ids {
            self.record(Event::MachineInterrupted { entry: *id })?;
        }
        Ok(ids)
    }

    /// Certificats des entrées qui comptent, dans l'ordre du lot.
    pub fn certificates(&self) -> Vec<&CertificateRef> {
        self.state
            .entries
            .iter()
            .filter(|e| e.status != EntryStatus::Replaced)
            .flat_map(|e| e.certificates.iter())
            .collect()
    }

    /// Empreinte SHA-256 du fichier journal.
    pub fn journal_sha256(&self) -> Result<String, String> {
        let path = self.dir.join(JOURNAL_FILE);
        fs::read(&path)
            .map(|bytes| sha256_hex(&bytes))
            .map_err(|e| format!("{} : {e}", path.display()))
    }

    /// Clôture : plus aucune écriture ensuite. `manifest_sha256` est
    /// l'empreinte du manifeste signé déjà écrit dans le dossier.
    pub fn close(&mut self, manifest_sha256: &str) -> Result<(), String> {
        self.ensure_open()?;
        let certificates = u32::try_from(self.certificates().len()).unwrap_or(u32::MAX);
        self.record(Event::LotClosed {
            certificates,
            manifest_sha256: manifest_sha256.to_string(),
        })
    }

    /// Abandon d'un lot sans certificat : journalisé, plus aucune écriture
    /// ensuite. Refusé dès qu'un certificat est enregistré (il faut alors
    /// clôturer, pour que le certificat figure dans un manifeste).
    pub fn abandon(&mut self) -> Result<(), String> {
        self.ensure_open()?;
        let certificates = self.certificates().len();
        if certificates > 0 {
            let registered = if certificates == 1 {
                "certificat enregistré"
            } else {
                "certificats enregistrés"
            };
            return Err(format!(
                "Lot {} : {certificates} {registered}, abandon impossible",
                self.state.id
            ));
        }
        let entries = self
            .state
            .entries
            .iter()
            .filter(|e| e.status != EntryStatus::Replaced)
            .count();
        self.record(Event::LotAbandoned {
            entries: u32::try_from(entries).unwrap_or(u32::MAX),
        })
    }

    /// Met de côté le dossier d'un lot ouvert qui ne peut pas être repris
    /// (journal rompu, `lot.json` en avance) : renommé intact sous
    /// `archive_root` en `<id>-inutilisable-<date>`, pour examen. Il n'est
    /// plus ni repris (`find_open`) ni exporté (son identifiant n'est plus
    /// celui de son dossier) ; un nouveau lot peut être ouvert.
    pub fn set_aside(dir: &Path, archive_root: &Path) -> Result<PathBuf, String> {
        let id = dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("{} : nom de lot illisible", dir.display()))?;
        create_private_dir(archive_root)?;
        let stamp = crate::clock::now().format("%Y%m%d-%H%M%S");
        let target = archive_root.join(format!("{id}-inutilisable-{stamp}"));
        if target.exists() {
            return Err(format!("{} existe déjà", target.display()));
        }
        fs::rename(dir, &target)
            .map_err(|e| format!("{} → {} : {e}", dir.display(), target.display()))?;
        fsync_dir(archive_root)?;
        Ok(target)
    }

    /// Déplace un lot clôturé ou abandonné sous `archive_root` (même
    /// support : renommage).
    pub fn archive(self, archive_root: &Path) -> Result<PathBuf, String> {
        if self.state.status == LotStatus::Open {
            return Err(format!("Lot {} non clôturé", self.state.id));
        }
        create_private_dir(archive_root)?;
        let target = archive_root.join(&self.state.id);
        fs::rename(&self.dir, &target)
            .map_err(|e| format!("{} → {} : {e}", self.dir.display(), target.display()))?;
        fsync_dir(archive_root)?;
        Ok(target)
    }

    /// Entrée `id`.
    fn entry(&self, id: u32) -> Result<&MachineEntry, String> {
        self.state
            .entries
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("entrée {id} inconnue"))
    }

    /// Écrit `event` au journal, puis l'applique à l'état et enregistre
    /// `lot.json`. Journal refusé : rien ne change. `lot.json` refusé :
    /// l'état en mémoire suit le journal (référence) et l'erreur remonte ;
    /// la reprise du prochain démarrage rattrape `lot.json`.
    fn record(&mut self, event: Event) -> Result<(), String> {
        let line = self.append(event)?;
        apply(&mut self.state, &line)?;
        self.state.journal_seq = Some(line.seq);
        self.save()
    }

    /// Reprise au démarrage d'un lot ouvert, avant toute écriture :
    /// - dernière ligne du journal sans fin de ligne : complète (seule la
    ///   fin de ligne manque), elle est gardée ; incomplète (coupure pendant
    ///   son écriture), elle est retirée et le retrait est journalisé ;
    /// - lignes du journal que `lot.json` ne reflète pas encore (écriture de
    ///   `lot.json` refusée après celle du journal) : rejouées.
    ///
    /// Une rupture ailleurs dans le journal reste une erreur (altération).
    /// Le lot peut en sortir clôturé ou abandonné (coupure juste après).
    pub fn recover(&mut self) -> Result<Recovery, String> {
        let path = self.dir.join(JOURNAL_FILE);
        let mut bytes = fs::read(&path).map_err(|e| format!("{} : {e}", path.display()))?;
        let mut report = Recovery::default();
        let cut = match bytes.last() {
            None | Some(b'\n') => bytes.len(),
            Some(_) => bytes.iter().rposition(|b| *b == b'\n').map_or(0, |p| p + 1),
        };
        let mut discarded: Vec<u8> = Vec::new();
        if cut < bytes.len() {
            let tail = &bytes[cut..];
            if serde_json::from_slice::<JournalLine>(tail).is_ok() {
                // Seule la fin de ligne manque : rétablie, la chaîne
                // vérifie ensuite la ligne.
                let mut file = OpenOptions::new()
                    .append(true)
                    .open(&path)
                    .map_err(|e| format!("{} : {e}", path.display()))?;
                file.write_all(b"\n")
                    .and_then(|()| file.sync_all())
                    .map_err(|e| format!("{} : {e}", path.display()))?;
                bytes.push(b'\n');
            } else {
                discarded = tail.to_vec();
                bytes.truncate(cut);
            }
        }
        let text = std::str::from_utf8(&bytes).map_err(|e| format!("{} : {e}", path.display()))?;
        let lines = parse_journal(text)?;
        let last = lines.last().map_or(0, |l| l.seq);
        if let Some(seq) = self.state.journal_seq {
            if seq > last {
                return Err(format!(
                    "{} : lot.json reflète la ligne {seq}, le journal s'arrête à {last}",
                    path.display()
                ));
            }
            for line in lines.iter().filter(|l| l.seq > seq) {
                apply(&mut self.state, line)
                    .map_err(|e| format!("journal ligne {} : {e}", line.seq))?;
                report.replayed += 1;
            }
            if report.replayed > 0 {
                self.state.journal_seq = Some(last);
                self.save()?;
            }
        }
        if !discarded.is_empty() {
            if self.state.status != LotStatus::Open {
                return Err(format!(
                    "{} : ligne incomplète après la fin du lot",
                    path.display()
                ));
            }
            let file = OpenOptions::new()
                .write(true)
                .open(&path)
                .map_err(|e| format!("{} : {e}", path.display()))?;
            file.set_len(cut as u64)
                .and_then(|()| file.sync_all())
                .map_err(|e| format!("{} : {e}", path.display()))?;
            report.discarded_bytes = discarded.len() as u64;
            self.record(Event::JournalRepaired {
                discarded_bytes: report.discarded_bytes,
                discarded_sha256: sha256_hex(&discarded),
            })?;
        }
        Ok(report)
    }

    fn append(&self, event: Event) -> Result<JournalLine, String> {
        let path = self.dir.join(JOURNAL_FILE);
        let (seq, prev) = match read_journal(&path) {
            Ok(lines) => lines
                .last()
                .map(|l| (l.seq + 1, l.sha256.clone()))
                .unwrap_or((1, GENESIS.to_string())),
            Err(e) if !path.exists() => {
                let _ = e;
                (1, GENESIS.to_string())
            }
            Err(e) => return Err(e),
        };
        let mut line = JournalLine {
            seq,
            at: now_stamp(),
            prev,
            event,
            sha256: String::new(),
        };
        line.sha256 = line.compute_sha256()?;
        let mut text = serde_json::to_string(&line).map_err(|e| e.to_string())?;
        text.push('\n');
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("{} : {e}", path.display()))?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| format!("{} : {e}", path.display()))?;
        Ok(line)
    }

    fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.state).map_err(|e| e.to_string())?;
        write_atomic_sync(&self.dir.join(LOT_FILE), json.as_bytes())
    }
}

/// Relit le journal et vérifie la chaîne : numéros consécutifs, chaque
/// `prev` égal à l'empreinte de la ligne précédente, chaque empreinte
/// recalculée identique. Erreur à la première rupture.
pub fn read_journal(path: &Path) -> Result<Vec<JournalLine>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{} : {e}", path.display()))?;
    parse_journal(&text)
}

/// Bilan de [`Lot::recover`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Recovery {
    /// Lignes du journal rejouées dans `lot.json`.
    pub replayed: usize,
    /// Octets d'une dernière ligne incomplète retirés (0 : aucun).
    pub discarded_bytes: u64,
}

/// Effet d'une ligne du journal sur l'état : seule transition de l'état,
/// en direct comme à la reprise (mêmes horodatages : ceux de la ligne).
fn apply(state: &mut LotState, line: &JournalLine) -> Result<(), String> {
    fn entry(state: &mut LotState, id: u32) -> Result<&mut MachineEntry, String> {
        state
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("entrée {id} inconnue"))
    }
    let at = line.at.clone();
    match &line.event {
        Event::LotOpened { .. } | Event::JournalRepaired { .. } => {}
        Event::MachineStarted {
            entry: id,
            machine,
            disks,
            session_id,
        } => {
            if state.entries.iter().any(|e| e.id == *id) {
                return Err(format!("entrée {id} déjà présente"));
            }
            state.next_entry_id = state.next_entry_id.max(id.saturating_add(1));
            state.entries.push(MachineEntry {
                id: *id,
                machine: machine.clone(),
                disks: disks.clone(),
                session_id: session_id.clone(),
                started_at: at,
                finished_at: None,
                status: EntryStatus::InProgress,
                certificates: Vec::new(),
                replaced_by: None,
            });
        }
        Event::MachineFinished {
            entry: id,
            status,
            certificates,
        } => {
            let e = entry(state, *id)?;
            e.status = *status;
            e.finished_at = Some(at);
            e.certificates = certificates.clone();
        }
        Event::MachineInterrupted { entry: id } => {
            let e = entry(state, *id)?;
            e.status = EntryStatus::Interrupted;
            e.finished_at = Some(at);
        }
        Event::CertificateUpdated {
            entry: id,
            certificate_id,
            certificate_sha256,
            ..
        } => {
            let e = entry(state, *id)?;
            let cert = e
                .certificates
                .iter_mut()
                .find(|c| &c.certificate_id == certificate_id)
                .ok_or_else(|| format!("certificat {certificate_id} inconnu de l'entrée {id}"))?;
            cert.sha256 = certificate_sha256.clone();
        }
        Event::MachineReplaced { entry: id, by } => {
            let e = entry(state, *id)?;
            e.status = EntryStatus::Replaced;
            e.replaced_by = Some(*by);
        }
        Event::LotClosed { .. } => {
            state.status = LotStatus::Closed;
            state.closed_at = Some(at);
        }
        Event::LotAbandoned { .. } => {
            state.status = LotStatus::Abandoned;
            state.closed_at = Some(at);
        }
    }
    Ok(())
}

/// Vérifie la chaîne d'un journal déjà lu (voir [`read_journal`]).
fn parse_journal(text: &str) -> Result<Vec<JournalLine>, String> {
    let mut lines = Vec::new();
    let mut prev = GENESIS.to_string();
    for (n, raw) in text.lines().enumerate() {
        if raw.trim().is_empty() {
            continue;
        }
        let line: JournalLine =
            serde_json::from_str(raw).map_err(|e| format!("journal ligne {} : {e}", n + 1))?;
        let expected_seq = lines.len() as u64 + 1;
        if line.seq != expected_seq {
            return Err(format!(
                "journal ligne {} : numéro {} attendu, {} lu",
                n + 1,
                expected_seq,
                line.seq
            ));
        }
        if line.prev != prev {
            return Err(format!("journal ligne {} : chaîne rompue", n + 1));
        }
        if line.compute_sha256()? != line.sha256 {
            return Err(format!("journal ligne {} : empreinte altérée", n + 1));
        }
        prev = line.sha256.clone();
        lines.push(line);
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    fn machine(serial: &str) -> MachineIdentity {
        MachineIdentity {
            manufacturer: "Dell".into(),
            model: "Latitude".into(),
            serial: serial.into(),
            hostname: "live".into(),
        }
    }

    fn disk(serial: &str) -> DiskIdentity {
        DiskIdentity {
            name: "nvme0n1".into(),
            model: "NVMe".into(),
            serial: serial.into(),
            size_bytes: Some(512_000_000_000),
        }
    }

    fn test_attestation() -> secmet_attest::model::Attestation {
        use secmet_attest::model::*;
        Attestation {
            version: secmet_attest::model::SCHEMA_VERSION,
            certificate_id: "SEC-20261105-TEST-sda".into(),
            session_id: "SEC-20261105-TEST".into(),
            issued_at: "2026-11-05 10:00:00".into(),
            operator: "Jean".into(),
            software: "secmet 0.3.9".into(),
            disk: DiskFacts {
                name: "sda".into(),
                model: "Disk".into(),
                serial: "S1".into(),
                firmware: "F1".into(),
                media: "SSD SATA".into(),
                transport: "sata".into(),
                capacity: "500 GB".into(),
                size_bytes: Some(500_000_000_000),
                block_size: Some(512),
            },
            erasure: ErasureFacts {
                method_code: "ATA_SANITIZE_BLOCK_ERASE".into(),
                method_label: "ATA SANITIZE".into(),
                nist_level: NistLevel::Purge,
                policy: "nist-800-88r1".into(),
                outcome: Outcome::Success,
                started_at: None,
                finished_at: None,
                duration_seconds: None,
                caveats: vec![],
                disposition: None,
                disposition_reasons: vec![],
            },
            validation: ValidationFacts {
                kind: "canaries".into(),
                seed: Some("ab".repeat(32)),
                samples: 1003,
                anomalies: 0,
                evidence_sha256: "00".repeat(32),
                residual_signatures: vec![],
                verify_status: "OK".into(),
            },
            bench: BenchFacts {
                manufacturer: "Dell".into(),
                model: "Latitude".into(),
                serial: "M1".into(),
            },
            report_sha256: None,
        }
    }

    fn cert(id: &str) -> CertificateRef {
        CertificateRef {
            certificate_id: id.into(),
            file: format!("{id}.json"),
            sha256: "ab".repeat(32),
        }
    }

    #[test]
    fn export_archived_copies_closed_lots_once() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("lots");
        let archive = tmp.path().join("archive");
        let mount = tmp.path().join("export");
        fs::create_dir_all(&mount).unwrap();

        // Un lot clôturé avec une attestation réelle et un PDF de session.
        let mut lot = Lot::open(&root, "Jean", "", "secmet 0.3.9", LotScope::Machines).unwrap();
        let identity = secmet_attest::sign::SigningIdentity::from_seed(&[7u8; 32]);
        let envelope = identity.sign(&test_attestation()).unwrap();
        let cert_dir = lot.certificates_dir();
        let cert_file = format!(
            "{}.json",
            export::safe_filename(&envelope.payload.certificate_id)
        );
        let json = serde_json::to_string(&envelope).unwrap();
        fs::write(cert_dir.join(&cert_file), &json).unwrap();
        let session_pdf = format!(
            "{}.pdf",
            export::safe_filename(&envelope.payload.session_id)
        );
        fs::write(cert_dir.join(&session_pdf), b"%PDF").unwrap();
        fs::write(cert_dir.join(format!("{}-lot.pdf", lot.id())), b"%PDF").unwrap();
        let entry = lot
            .start_machine(
                machine("M1"),
                vec![disk("D1")],
                &envelope.payload.session_id,
            )
            .unwrap();
        let r = CertificateRef {
            certificate_id: envelope.payload.certificate_id.clone(),
            file: cert_file.clone(),
            sha256: secmet_attest::manifest::envelope_sha256(&envelope).unwrap(),
        };
        lot.finish_machine(entry, EntryStatus::Finished, vec![r])
            .unwrap();
        fs::write(lot.manifest_path(), b"{}").unwrap();
        let key = PublicKeyInfo::from_hex(&identity.public_key_hex()).unwrap();
        write_public_key_file(lot.dir(), &key).unwrap();
        lot.close("00").unwrap();
        let id = lot.id().to_string();
        lot.archive(&archive).unwrap();

        // Un lot abandonné : rien à copier.
        let mut dropped = Lot::open(&root, "Jean", "", "secmet 0.3.9", LotScope::Machines).unwrap();
        dropped.abandon().unwrap();
        let dropped_id = dropped.id().to_string();
        dropped.archive(&archive).unwrap();

        let sync = export_archived(&archive, &mount, None);
        assert_eq!(sync.copied, vec![id.clone()]);
        assert!(sync.errors.is_empty());
        let out = mount.join(&id);
        let named_pdf = layout::with_machine_serial(&session_pdf, &envelope.payload.bench.serial);
        assert_ne!(named_pdf, session_pdf, "série du portable dans le nom");
        for f in [
            format!("groupe/{id}-lot.pdf"),
            format!("preuves/{id}-manifest.json"),
            format!("preuves/{cert_file}"),
            format!("certificats/{named_pdf}"),
            format!("preuves/{}", public_key_file_name(&identity.key_id())),
        ] {
            assert!(out.join(&f).is_file(), "{f} attendu dans l'export");
        }
        // Rien à plat à la racine du lot.
        assert!(fs::read_dir(&out)
            .unwrap()
            .flatten()
            .all(|e| e.path().is_dir()));
        assert!(!mount.join(&dropped_id).exists());

        // Deuxième passage : déjà présent ; `only` force la recopie.
        let again = export_archived(&archive, &mount, None);
        assert_eq!(again.present, vec![id.clone()]);
        assert!(again.copied.is_empty());
        let forced = export_archived(&archive, &mount, Some(&id));
        assert_eq!(forced.copied, vec![id.clone()]);

        // Un lot livré à plat (avant ce rangement) compte comme présent :
        // pas de seconde copie à côté.
        let old = tmp.path().join("old-export");
        fs::create_dir_all(old.join(&id)).unwrap();
        fs::write(old.join(&id).join(format!("{id}-manifest.json")), b"{}").unwrap();
        let flat = export_archived(&archive, &old, None);
        assert_eq!(flat.present, vec![id.clone()]);
        assert!(!old.join(&id).join("preuves").exists());
    }

    #[test]
    fn certificates_outside_a_lot_are_arranged_in_the_output_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let names = [
            "SEC-1.pdf",
            "SEC-1-sda.json",
            "SEC-2-lot.pdf",
            "SEC-2-lot.json",
        ];
        let files: Vec<PathBuf> = names.iter().map(|n| dir.join(n)).collect();
        for f in &files {
            fs::write(f, b"x").unwrap();
        }
        // Un fichier de l'utilisateur dans le dossier : laissé en place.
        fs::write(dir.join("notes.txt"), b"mine").unwrap();
        let moved = arrange_in_place(dir, &files).unwrap();
        assert_eq!(moved[0], dir.join("certificats/SEC-1.pdf"));
        assert_eq!(moved[1], dir.join("preuves/SEC-1-sda.json"));
        assert_eq!(moved[2], dir.join("groupe/SEC-2-lot.pdf"));
        assert_eq!(moved[3], dir.join("preuves/SEC-2-lot.json"));
        assert!(moved.iter().all(|p| p.is_file()));
        assert!(files.iter().all(|p| !p.exists()));
        assert!(dir.join("notes.txt").is_file());
    }

    #[test]
    fn public_key_file_matches_attestation_key_pub() {
        let tmp = tempfile::tempdir().unwrap();
        let key_path = tmp.path().join(secmet_attest::keystore::KEY_FILE);
        let pub_path = secmet_attest::keystore::public_key_path(&key_path);
        // Pas encore de clé : rien n'est créé.
        assert_eq!(read_public_key(&pub_path).unwrap(), None);
        assert!(!key_path.exists() && !pub_path.exists());

        let identity = secmet_attest::keystore::create(
            &key_path,
            secmet_attest::keystore::CreateMode::FirstKey,
        )
        .unwrap();
        let info = read_public_key(&pub_path).unwrap().unwrap();
        assert_eq!(info.key_id, identity.key_id());
        assert_eq!(info.public_key, identity.public_key_hex());

        let lot_dir = tmp.path().join("lot");
        fs::create_dir_all(&lot_dir).unwrap();
        let written = write_public_key_file(&lot_dir, &info).unwrap();
        assert_eq!(
            written.file_name().unwrap().to_str().unwrap(),
            format!("cle-publique-secmet-{}.pub", identity.key_id())
        );
        assert_eq!(
            fs::read(&written).unwrap(),
            fs::read(&pub_path).unwrap(),
            "même contenu que attestation-key.pub"
        );
        fs::write(lot_dir.join("autre.pub"), b"x").unwrap();
        assert_eq!(public_key_files(&lot_dir), vec![written]);

        fs::write(&pub_path, "pas une clé\n").unwrap();
        assert!(read_public_key(&pub_path).is_err());
        assert_eq!(PublicKeyInfo::from_hex(&"ab".repeat(31)), None);
        assert_eq!(
            PublicKeyInfo::from_hex(&identity.public_key_hex().to_uppercase()),
            Some(info)
        );
    }

    #[test]
    fn only_the_export_partition_of_the_data_disk_is_used() {
        let m = |d: &str, t: &str| (PathBuf::from(d), PathBuf::from(t));
        let disk = |d: &Path| {
            let n = d.file_name()?.to_str()?;
            Some(n.trim_end_matches(char::is_numeric).to_string())
        };
        let is_export = |d: &Path| d.to_str().is_some_and(|s| s.ends_with('3'));
        let data = Path::new("/media/secmet-data/lots");
        // Deux clés SecMet : l'export retenu est celui du disque des données,
        // quel que soit l'ordre des montages.
        let mounts = vec![
            m("/dev/sda2", "/"),
            m("/dev/sdc3", "/media/autre-cle"),
            m("/dev/sdb2", "/media/secmet-data"),
            m("/dev/sdb3", "/media/secmet-export"),
        ];
        assert_eq!(
            export_beside(&mounts, data, disk, is_export),
            Some(PathBuf::from("/media/secmet-export"))
        );
        // Export de la clé démarrée absent : pas celui de l'autre clé.
        let other_only = vec![
            m("/dev/sda2", "/"),
            m("/dev/sdb2", "/media/secmet-data"),
            m("/dev/sdc3", "/media/secmet-export"),
        ];
        assert_eq!(export_beside(&other_only, data, disk, is_export), None);
        // Données introuvables : rien.
        assert_eq!(export_beside(&[], data, disk, is_export), None);
    }

    #[test]
    fn lot_json_fields_used_as_paths_are_checked_on_load() {
        assert!(is_valid_lot_id("L-20261204-7QX2"));
        assert!(is_valid_lot_id("L-20261204-7QX2AB9Z"));
        assert!(is_valid_lot_id(&new_lot_id()));
        assert_eq!(new_lot_id().len(), "L-20261204-".len() + ID_SUFFIX_LEN);
        assert!(random_id_suffix()
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()));
        for bad in [
            "",
            "L-20261204-ABCDE",
            "L-2026120-ABCD",
            "L-20261204-abcd",
            "L-20261204-AB/C",
            "../L-20261204-ABCD",
            "X-20261204-ABCD",
        ] {
            assert!(!is_valid_lot_id(bad), "{bad}");
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("lots");
        let mut lot = Lot::open(&root, "Jean", "", "secmet 0.6.4", LotScope::Machines).unwrap();
        let e = lot
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        lot.finish_machine(e, EntryStatus::Finished, vec![cert("SEC-1-sda")])
            .unwrap();
        let file = lot.dir().join(LOT_FILE);
        let good = fs::read_to_string(&file).unwrap();
        assert!(Lot::load(lot.dir()).is_ok());

        let id = lot.id().to_string();
        let mut state: LotState = serde_json::from_str(&good).unwrap();
        state.id = "../../evil".into();
        fs::write(&file, serde_json::to_string_pretty(&state).unwrap()).unwrap();
        assert!(Lot::load(lot.dir())
            .unwrap_err()
            .contains("identifiant de lot invalide"));

        // Identifiant bien formé, mais celui d'un autre dossier.
        state.id = "L-20000101-AAAA".into();
        fs::write(&file, serde_json::to_string_pretty(&state).unwrap()).unwrap();
        assert!(Lot::load(lot.dir())
            .unwrap_err()
            .contains("pas dans son dossier"));

        state.id = id;
        for bad in ["../../../etc/passwd", "a/b.json", "..", ""] {
            state.entries[0].certificates[0].file = bad.into();
            fs::write(&file, serde_json::to_string_pretty(&state).unwrap()).unwrap();
            assert!(
                Lot::load(lot.dir())
                    .unwrap_err()
                    .contains("nom de certificat invalide"),
                "{bad}"
            );
        }
        fs::write(&file, &good).unwrap();
        assert!(Lot::load(lot.dir()).is_ok());
    }

    #[test]
    fn abandon_only_without_certificates_then_archive() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("lots");
        let mut lot = Lot::open(&root, "Jean", "", "secmet 0.3.9", LotScope::Machines).unwrap();
        let entry = lot
            .start_machine(machine("M1"), vec![disk("D1")], "S1")
            .unwrap();
        lot.finish_machine(entry, EntryStatus::Failed, vec![])
            .unwrap();
        lot.abandon().unwrap();
        assert_eq!(lot.state().status, LotStatus::Abandoned);
        assert!(lot.state().closed_at.is_some());
        assert!(lot.abandon().is_err(), "plus d'écriture après l'abandon");
        let lines = read_journal(&lot.dir().join(JOURNAL_FILE)).unwrap();
        assert_eq!(
            lines.last().unwrap().event,
            Event::LotAbandoned { entries: 1 }
        );
        assert!(Lot::find_open(&root).unwrap().is_none());
        let archived = lot.archive(&tmp.path().join("archive")).unwrap();
        assert_eq!(
            Lot::load(&archived).unwrap().state().status,
            LotStatus::Abandoned
        );

        let mut with_cert =
            Lot::open(&root, "Jean", "", "secmet 0.3.9", LotScope::Machines).unwrap();
        let entry = with_cert
            .start_machine(machine("M2"), vec![disk("D2")], "S2")
            .unwrap();
        with_cert
            .finish_machine(entry, EntryStatus::Finished, vec![cert("C1")])
            .unwrap();
        assert!(
            with_cert.abandon().is_err(),
            "un certificat impose la clôture"
        );
        assert_eq!(with_cert.state().status, LotStatus::Open);
    }

    #[test]
    fn full_lifecycle_and_chained_journal() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("lots");
        let mut lot = Lot::open(
            &root,
            "Jean",
            "client X",
            "secmet 0.3.1",
            LotScope::Machines,
        )
        .unwrap();
        assert!(lot.id().starts_with("L-"));
        assert!(lot.certificates_dir().is_dir());

        let e1 = lot
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        lot.finish_machine(e1, EntryStatus::Finished, vec![cert("SEC-1-nvme0n1")])
            .unwrap();
        let e2 = lot
            .start_machine(machine("PC2"), vec![disk("D2")], "SEC-2")
            .unwrap();
        lot.finish_machine(e2, EntryStatus::Failed, vec![]).unwrap();
        assert_eq!(lot.machines_count(), 2);
        assert_eq!(lot.certificates().len(), 1);

        // Rechargement : même état, journal intact.
        let reloaded = Lot::load(lot.dir()).unwrap();
        assert_eq!(reloaded.state(), lot.state());
        let lines = read_journal(&lot.dir().join(JOURNAL_FILE)).unwrap();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].prev, GENESIS);
        assert_eq!(lines[4].prev, lines[3].sha256);

        // Clôture puis archivage.
        let found = Lot::find_open(&root).unwrap().unwrap();
        assert_eq!(found.id(), lot.id());
        lot.close(&"cd".repeat(32)).unwrap();
        assert!(lot.start_machine(machine("PC3"), vec![], "SEC-3").is_err());
        assert!(Lot::find_open(&root).unwrap().is_none());
        let archived = lot.archive(&tmp.path().join("archive")).unwrap();
        assert!(archived.join(LOT_FILE).is_file());
        assert!(!root.join(archived.file_name().unwrap()).exists());
        let lines = read_journal(&archived.join(JOURNAL_FILE)).unwrap();
        assert!(matches!(
            lines.last().unwrap().event,
            Event::LotClosed {
                certificates: 1,
                ..
            }
        ));
    }

    #[test]
    fn regenerated_certificate_is_journaled() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        let e = lot
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        lot.finish_machine(e, EntryStatus::Finished, vec![cert("C1")])
            .unwrap();
        // Même empreinte : rien n'est journalisé.
        lot.update_certificate(e, "C1", &"ab".repeat(32)).unwrap();
        assert_eq!(
            read_journal(&lot.dir().join(JOURNAL_FILE)).unwrap().len(),
            3
        );
        // Nouvelle empreinte : état et journal mis à jour, chaîne intacte.
        lot.update_certificate(e, "C1", &"cd".repeat(32)).unwrap();
        assert_eq!(lot.certificates()[0].sha256, "cd".repeat(32));
        let lines = read_journal(&lot.dir().join(JOURNAL_FILE)).unwrap();
        assert_eq!(lines.len(), 4);
        assert!(matches!(
            &lines[3].event,
            Event::CertificateUpdated { entry, certificate_id, previous_sha256, .. }
                if *entry == e && certificate_id == "C1" && *previous_sha256 == "ab".repeat(32)
        ));
        let reloaded = Lot::load(lot.dir()).unwrap();
        assert_eq!(reloaded.certificates()[0].sha256, "cd".repeat(32));
        assert!(lot.update_certificate(e, "C9", "00").is_err());
    }

    #[test]
    fn disks_scope_ignores_the_bench_identity() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Disks).unwrap();
        let bench = machine("BANC-1");
        let e1 = lot
            .start_machine(bench.clone(), vec![disk("D1"), disk("D2")], "SEC-1")
            .unwrap();
        lot.finish_machine(e1, EntryStatus::Finished, vec![cert("C1"), cert("C2")])
            .unwrap();
        // Même banc, autres disques : pas un doublon.
        assert!(lot.find_previous(&bench, &[disk("D3")]).is_none());
        // Un disque qui repasse : doublon.
        assert!(lot.find_previous(&bench, &[disk("D2")]).is_some());
        let e2 = lot
            .start_machine(bench.clone(), vec![disk("D3")], "SEC-2")
            .unwrap();
        lot.finish_machine(e2, EntryStatus::Finished, vec![cert("C3")])
            .unwrap();
        assert_eq!(lot.machines_count(), 1);
        assert_eq!(lot.disks_count(), 3);
        assert_eq!(lot.units_count(), 3);
        let reloaded = Lot::load(lot.dir()).unwrap();
        assert_eq!(reloaded.state().scope, LotScope::Disks);
        // Un lot « machines » voit le même banc comme un doublon.
        let mut m = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        m.start_machine(bench.clone(), vec![disk("D1")], "SEC-9")
            .unwrap();
        assert!(m.find_previous(&bench, &[disk("D7")]).is_some());
        assert_eq!(m.units_count(), 1);
    }

    /// Coupure pendant l'écriture d'une ligne : retirée à la reprise, le
    /// retrait journalisé, la chaîne intacte, le lot utilisable (M1).
    #[test]
    fn truncated_last_line_is_repaired_and_journaled() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        let e = lot
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        let path = lot.dir().join(JOURNAL_FILE);
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(b"{\"seq\":3,\"at\":\"2026-12-08 1").unwrap();
        drop(f);
        assert!(read_journal(&path).is_err());

        let mut lot = Lot::load(lot.dir()).unwrap();
        let report = lot.recover().unwrap();
        assert_eq!(report.discarded_bytes, 27);
        assert_eq!(report.replayed, 0);
        let lines = read_journal(&path).unwrap();
        assert_eq!(lines.len(), 3);
        assert!(matches!(
            lines[2].event,
            Event::JournalRepaired {
                discarded_bytes: 27,
                ..
            }
        ));
        lot.finish_machine(e, EntryStatus::Finished, vec![cert("C1")])
            .unwrap();
        assert_eq!(read_journal(&path).unwrap().len(), 4);
        assert_eq!(Lot::load(lot.dir()).unwrap().state().journal_seq, Some(4));
    }

    /// Ligne complète dont seule la fin de ligne manque : gardée.
    #[test]
    fn complete_last_line_without_newline_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        lot.start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        let path = lot.dir().join(JOURNAL_FILE);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.trim_end_matches('\n')).unwrap();
        let mut lot = Lot::load(lot.dir()).unwrap();
        assert_eq!(lot.recover().unwrap(), Recovery::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    /// `lot.json` en retard sur le journal (écriture refusée après celle du
    /// journal) : les lignes manquantes sont rejouées, aucun numéro
    /// d'entrée n'est réutilisé, une machine conclue le reste (M1).
    #[test]
    fn lot_json_behind_the_journal_is_replayed() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        let a = lot
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        let stale = fs::read(lot.dir().join(LOT_FILE)).unwrap();
        lot.finish_machine(a, EntryStatus::Finished, vec![cert("C1")])
            .unwrap();
        let b = lot
            .start_machine(machine("PC2"), vec![disk("D2")], "SEC-2")
            .unwrap();
        lot.replace(a, b).unwrap();
        let expected = Lot::load(lot.dir()).unwrap().state().clone();
        fs::write(lot.dir().join(LOT_FILE), &stale).unwrap();

        let mut lot = Lot::load(lot.dir()).unwrap();
        assert_eq!(lot.state().entries.len(), 1);
        let report = lot.recover().unwrap();
        assert_eq!(report.replayed, 3);
        assert_eq!(lot.state(), &expected);
        assert_eq!(Lot::load(lot.dir()).unwrap().state(), &expected);
        // Reprise sans retard : rien ne change.
        assert_eq!(lot.recover().unwrap(), Recovery::default());
        assert!(lot.mark_interrupted().unwrap() == vec![b]);
        let c = lot
            .start_machine(machine("PC3"), vec![disk("D3")], "SEC-3")
            .unwrap();
        assert_eq!(c, 3);
    }

    /// Clôture journalisée mais `lot.json` resté ouvert : le lot repris est
    /// clôturé, plus aucune écriture.
    #[test]
    fn a_journaled_closure_is_replayed() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        let a = lot
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        lot.finish_machine(a, EntryStatus::Finished, vec![cert("C1")])
            .unwrap();
        let stale = fs::read(lot.dir().join(LOT_FILE)).unwrap();
        lot.close(&"cd".repeat(32)).unwrap();
        fs::write(lot.dir().join(LOT_FILE), &stale).unwrap();
        let mut lot = Lot::load(lot.dir()).unwrap();
        assert_eq!(lot.state().status, LotStatus::Open);
        assert_eq!(lot.recover().unwrap().replayed, 1);
        assert_eq!(lot.state().status, LotStatus::Closed);
        assert!(lot.mark_interrupted().is_ok());
        assert!(lot.start_machine(machine("PC2"), vec![], "S").is_err());
    }

    /// Altération au milieu du journal, ou `lot.json` en avance : la reprise
    /// refuse, rien n'est écrit.
    #[test]
    fn recovery_refuses_a_broken_chain_or_a_state_ahead() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        lot.start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        let path = lot.dir().join(JOURNAL_FILE);
        let original = fs::read_to_string(&path).unwrap();
        fs::write(&path, original.replace("\"Jean\"", "\"Paul\"")).unwrap();
        let mut broken = Lot::load(lot.dir()).unwrap();
        assert!(broken.recover().unwrap_err().contains("empreinte altérée"));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("\"Jean\"", "\"Paul\"")
        );

        fs::write(&path, &original).unwrap();
        let mut ahead = Lot::load(lot.dir()).unwrap();
        ahead.state.journal_seq = Some(9);
        assert!(ahead.recover().unwrap_err().contains("s'arrête à 2"));
    }

    /// lot.json illisible : signalé tant qu'il ne se dit pas clôturé.
    #[test]
    fn unreadable_lots_are_reported_unless_closed() {
        let tmp = tempfile::tempdir().unwrap();
        let lots = tmp.path();
        let good = Lot::open(lots, "Jean", "", "secmet", LotScope::Machines).unwrap();
        for (name, text) in [
            ("L-20261208-BAD1", "{"),
            (
                "L-20261208-BAD2",
                "{\n  \"status\": \"open\",\n  \"id\": 3\n}",
            ),
            (
                "L-20261208-OLD1",
                "{\n  \"status\": \"closed\",\n  \"id\": 3\n}",
            ),
            // Compact : le script ne lit pas son statut, ouvert pour lui.
            ("L-20261208-ONE1", r#"{"status": "closed", "id": 3}"#),
        ] {
            fs::create_dir(lots.join(name)).unwrap();
            fs::write(lots.join(name).join(LOT_FILE), text).unwrap();
        }
        // Lien : signalé, jamais suivi (ici vers un tube, qui bloquerait).
        let fifo = lots.join("tube");
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        fs::create_dir(lots.join("L-20261208-LNK1")).unwrap();
        std::os::unix::fs::symlink(&fifo, lots.join("L-20261208-LNK1").join(LOT_FILE)).unwrap();
        let found: Vec<String> = Lot::unreadable_open(lots)
            .into_iter()
            .map(|(dir, _)| dir.file_name().unwrap().to_str().unwrap().to_string())
            .collect();
        assert_eq!(
            found,
            [
                "L-20261208-BAD1",
                "L-20261208-BAD2",
                "L-20261208-LNK1",
                "L-20261208-ONE1"
            ]
        );
        assert_eq!(Lot::find_open(lots).unwrap().unwrap().id(), good.id());
    }

    /// Lot impossible à reprendre : mis de côté intact, plus repris ni
    /// exporté, un nouveau lot peut s'ouvrir.
    #[test]
    fn an_unrecoverable_lot_is_set_aside() {
        let tmp = tempfile::tempdir().unwrap();
        let lots = tmp.path().join("lots");
        let archive = tmp.path().join("archive");
        let mut lot = Lot::open(&lots, "Jean", "", "secmet", LotScope::Machines).unwrap();
        lot.start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        let path = lot.dir().join(JOURNAL_FILE);
        let journal = fs::read_to_string(&path)
            .unwrap()
            .replace("\"Jean\"", "\"Paul\"");
        fs::write(&path, &journal).unwrap();
        let mut found = Lot::find_open(&lots).unwrap().unwrap();
        assert!(found.recover().is_err());

        let aside = Lot::set_aside(found.dir(), &archive).unwrap();
        assert!(aside
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with(&format!("{}-inutilisable-", lot.id())));
        assert_eq!(
            fs::read_to_string(aside.join(JOURNAL_FILE)).unwrap(),
            journal
        );
        assert!(Lot::find_open(&lots).unwrap().is_none());
        let mount = tmp.path().join("export");
        fs::create_dir(&mount).unwrap();
        let sync = export_archived(&archive, &mount, None);
        assert!(sync.copied.is_empty() && sync.errors.is_empty());
        assert!(Lot::open(&lots, "Jean", "", "secmet", LotScope::Machines).is_ok());
    }

    /// Lot d'une version antérieure (sans `journal_seq`) : rien de rejoué.
    #[test]
    fn a_legacy_lot_is_not_replayed() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        lot.start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        let json = fs::read_to_string(lot.dir().join(LOT_FILE)).unwrap();
        assert!(json.contains("\"journal_seq\": 2"));
        let legacy: String = json
            .lines()
            .filter(|l| !l.contains("journal_seq"))
            .collect::<Vec<_>>()
            .join("\n")
            .replace("\"next_entry_id\": 2,", "\"next_entry_id\": 2");
        fs::write(lot.dir().join(LOT_FILE), legacy).unwrap();
        let mut lot = Lot::load(lot.dir()).unwrap();
        assert_eq!(lot.state().journal_seq, None);
        assert_eq!(lot.recover().unwrap(), Recovery::default());
    }

    #[test]
    fn journal_tampering_is_detected() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        let e = lot
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        lot.finish_machine(e, EntryStatus::Finished, vec![cert("C1")])
            .unwrap();
        let path = lot.dir().join(JOURNAL_FILE);
        let original = fs::read_to_string(&path).unwrap();

        // Ligne modifiée.
        fs::write(&path, original.replace("\"Jean\"", "\"Paul\"")).unwrap();
        assert!(read_journal(&path)
            .unwrap_err()
            .contains("empreinte altérée"));
        // Ligne supprimée au milieu.
        let mut lines: Vec<&str> = original.lines().collect();
        lines.remove(1);
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        assert!(read_journal(&path).is_err());
        // Intact.
        fs::write(&path, &original).unwrap();
        assert_eq!(read_journal(&path).unwrap().len(), 3);
    }

    #[test]
    fn interrupted_entries_and_duplicates() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        let e1 = lot
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-1")
            .unwrap();
        // Coupure : rien de conclu. Au démarrage suivant :
        let mut again = Lot::load(lot.dir()).unwrap();
        assert_eq!(again.mark_interrupted().unwrap(), vec![e1]);
        assert_eq!(again.mark_interrupted().unwrap(), Vec::<u32>::new());
        assert_eq!(again.state().entries[0].status, EntryStatus::Interrupted);

        // Même machine refaite : détectée par la série DMI, puis remplacée.
        let previous = again
            .find_previous(&machine("PC1"), &[disk("D9")])
            .unwrap()
            .id;
        assert_eq!(previous, e1);
        let e2 = again
            .start_machine(machine("PC1"), vec![disk("D1")], "SEC-2")
            .unwrap();
        again.replace(previous, e2).unwrap();
        assert_eq!(again.state().entries[0].status, EntryStatus::Replaced);
        assert_eq!(again.state().entries[0].replaced_by, Some(e2));
        assert_eq!(again.machines_count(), 1);
        // Détection par les disques quand la série machine manque.
        assert_eq!(
            again.find_previous(&machine(""), &[disk("D1")]).unwrap().id,
            e2
        );
        assert!(again.find_previous(&machine(""), &[disk("ZZ")]).is_none());
    }

    #[test]
    fn factory_machine_serials_are_never_the_same_machine() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        lot.start_machine(machine("To Be Filled By O.E.M."), vec![disk("D1")], "SEC-1")
            .unwrap();
        lot.start_machine(machine("Default string"), vec![disk("D2")], "SEC-2")
            .unwrap();
        // Une troisième carte d'usine n'est pas « déjà dans le lot » :
        // « Remplacer » n'est pas proposé, rien n'est retiré du lot.
        assert!(lot
            .find_previous(&machine("To Be Filled By O.E.M."), &[disk("D3")])
            .is_none());
        // Mêmes disques : c'est bien la même machine refaite.
        assert!(lot
            .find_previous(&machine("To Be Filled By O.E.M."), &[disk("D1")])
            .is_some());
        // Disques à série d'usine : n'identifient rien non plus.
        lot.start_machine(machine(""), vec![disk("0000000000")], "SEC-0")
            .unwrap();
        assert!(lot
            .find_previous(&machine(""), &[disk("0000000000")])
            .is_none());
        // Chaque session sans série vraie compte une machine, comme le PDF ;
        // une relance dans la même session ne compte pas deux fois.
        lot.start_machine(machine(""), vec![disk("D4")], "SEC-3")
            .unwrap();
        lot.start_machine(machine(""), vec![disk("D4")], "SEC-3")
            .unwrap();
        assert_eq!(lot.machines_count(), 4);
    }

    #[test]
    fn open_requires_operator_and_rejects_bad_finish_status() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(Lot::open(tmp.path(), "  ", "", "secmet", LotScope::Machines).is_err());
        let mut lot = Lot::open(tmp.path(), "Jean", "", "secmet", LotScope::Machines).unwrap();
        let e = lot.start_machine(machine("PC1"), vec![], "SEC-1").unwrap();
        assert!(lot
            .finish_machine(e, EntryStatus::Interrupted, vec![])
            .is_err());
        assert!(lot
            .finish_machine(99, EntryStatus::Finished, vec![])
            .is_err());
    }

    /// Format lu en `sh` par `secmet-app-update` (clé USB, décision D14) :
    /// statut et logiciel du lot sur une ligne indentée de deux espaces,
    /// statuts des entrées machine plus indentés.
    #[test]
    fn lot_json_format_read_by_live_app_update() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lot = Lot::open(
            tmp.path(),
            "Jean",
            "",
            &crate::certificate::software_line(),
            LotScope::Machines,
        )
        .unwrap();
        let e = lot.start_machine(machine("PC1"), vec![], "SEC-1").unwrap();
        lot.finish_machine(e, EntryStatus::Finished, vec![])
            .unwrap();
        let read = |lot: &Lot| fs::read_to_string(lot.dir.join(LOT_FILE)).unwrap();
        let text = read(&lot);
        let software = format!("  \"software\": \"secmet {}\",", env!("CARGO_PKG_VERSION"));
        assert!(text.lines().any(|l| l == software), "{text}");
        let top_status: Vec<&str> = text
            .lines()
            .filter(|l| l.starts_with("  \"status\": "))
            .collect();
        assert_eq!(top_status, ["  \"status\": \"open\","], "{text}");
        assert!(text.lines().any(|l| l == "      \"status\": \"finished\","));
        lot.close(&"0".repeat(64)).unwrap();
        assert!(read(&lot).lines().any(|l| l == "  \"status\": \"closed\","));
    }
}
