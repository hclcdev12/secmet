//! Regroupement de lots clôturés : plusieurs clés SecMet traitent une même
//! mission (par exemple 100 portables sur 5 clés, un lot par clé), et le
//! client veut un seul livrable.
//!
//! Le regroupement **ne ré-atteste rien** et n'est pas signé (phase 1) :
//! il vérifie chaque lot (manifeste signé, attestations, empreintes),
//! recopie les fichiers d'origine tels quels dans `sources/<clé>/<lot>/`
//! et produit une synthèse (PDF et index JSON). La preuve reste celle des
//! lots : chaque manifeste et chaque attestation se vérifie avec
//! `secmet-verify`, comme avant le regroupement.
//!
//! Règles :
//! - seul un lot clôturé (manifeste signé présent) est accepté ;
//! - un même lot ajouté deux fois n'est compté qu'une fois ; deux lots de
//!   même identifiant mais de contenus différents sont refusés ;
//! - un disque (même numéro de série et même modèle) présent dans plusieurs
//!   lots, typiquement un portable repassé sur une autre clé : le dernier
//!   effacement réussi compte, les autres sont marqués « repassé » ;
//! - des références client différentes donnent un avertissement ;
//! - les machines (portables) sont listées par numéro de série du poste
//!   (`bench` de l'attestation), pour repérer un portable oublié.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::export::safe_filename;
use crate::layout;
use crate::manifest::{self, SignedManifest};
use crate::model::{Disposition, Outcome};
use crate::sign::{self, SignedAttestation};
use crate::{sha256_file_hex, sha256_hex};

/// Suffixe du manifeste signé d'un lot (`<LOT-ID>-manifest.json`).
pub const MANIFEST_SUFFIX: &str = "-manifest.json";
/// Dossier des fichiers d'origine dans un regroupement.
pub const SOURCES_DIR: &str = "sources";
/// Version du format de l'index JSON.
pub const INDEX_VERSION: u32 = 1;

/// Un fichier d'un lot source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Chemin relatif dans le dossier du lot (`preuves/SEC-….json`, ou le
    /// seul nom pour un lot à plat), séparé par `/`.
    pub name: String,
    /// Chemin d'origine.
    pub path: PathBuf,
    /// SHA-256 du contenu.
    pub sha256: String,
    /// Couvert par la signature du lot et vérifié : manifeste, attestations,
    /// clé publique jointe. Les PDF et autres fichiers ne le sont pas : ce
    /// sont des copies de lecture, qui ont pu être modifiées.
    pub signed: bool,
}

/// Un lot clôturé, vérifié.
#[derive(Debug, Clone)]
pub struct SourceLot {
    /// Dossier d'origine (`SECMET-EXP/<LOT>/`).
    pub dir: PathBuf,
    /// Manifeste signé.
    pub manifest: SignedManifest,
    /// Attestations, dans l'ordre du manifeste.
    pub certificates: Vec<SignedAttestation>,
    /// Fichiers du dossier, recopiés tels quels.
    pub files: Vec<SourceFile>,
}

impl SourceLot {
    /// Identifiant du lot.
    pub fn lot_id(&self) -> &str {
        &self.manifest.payload.lot_id
    }

    /// Identifiant de la clé qui a signé le lot.
    pub fn key_id(&self) -> &str {
        &self.manifest.key_id
    }

    /// Référence client, sans espaces de bord.
    pub fn reference(&self) -> &str {
        self.manifest.payload.reference.trim()
    }
}

/// Nom du fichier de manifeste dans `dir`, s'il y en a exactement un.
fn find_manifest(dir: &Path) -> Result<Option<PathBuf>, String> {
    let mut found = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(MANIFEST_SUFFIX) && entry.path().is_file() {
            found.push(entry.path());
        }
    }
    match found.len() {
        0 => Ok(None),
        1 => Ok(found.pop()),
        _ => Err(format!(
            "{} : plusieurs manifestes dans le même dossier",
            dir.display()
        )),
    }
}

/// Manifeste d'un lot livré désigné par `dir` : le dossier du lot (rangé
/// en `groupe/`, `certificats/`, `preuves/` ou à plat, comme avant ce
/// rangement) ou un de ses sous-dossiers.
fn lot_manifest(dir: &Path) -> Result<Option<PathBuf>, String> {
    find_manifest(&layout::proofs_dir(&layout::lot_root(dir)))
}

/// Taille maximale d'un fichier d'un lot (les PDF d'un gros lot restent
/// loin en dessous).
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Nombre maximal de fichiers d'un lot.
const MAX_FILES: usize = 20_000;
/// Taille maximale d'un JSON lu (manifeste, attestation).
const MAX_JSON_BYTES: u64 = 8 * 1024 * 1024;

/// Lit un JSON d'au plus [`MAX_JSON_BYTES`] : un fichier géant déposé sur
/// une clé ne doit pas épuiser la mémoire.
fn read_json_text(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    let mut text = String::new();
    file.take(MAX_JSON_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_JSON_BYTES {
        return Err(std::io::Error::other("fichier trop gros"));
    }
    Ok(text)
}

/// Fichiers d'un lot livré, nommés par leur chemin relatif
/// (`preuves/SEC-….json`, ou `SEC-….json` à plat). Seuls les fichiers
/// ordinaires de la racine et des dossiers `groupe/`, `certificats/`,
/// `preuves/` sont pris ; un lien symbolique (ou une jonction Windows)
/// fait refuser le lot : il pourrait faire recopier dans le livrable un
/// fichier de l'opérateur, sa clé de signature par exemple.
fn lot_files(root: &Path, rel: &Path, files: &mut Vec<SourceFile>) -> Result<(), String> {
    let dir = root.join(rel);
    let entries = fs::read_dir(&dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.ends_with(".tmp") {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|e| format!("{} : {e}", path.display()))?;
        if kind.is_symlink() {
            return Err(format!(
                "{} : lien symbolique dans le lot, refusé (un lot SecMet n'en contient jamais)",
                path.display()
            ));
        }
        if kind.is_dir() {
            let known = [
                layout::GROUPED_DIR,
                layout::CERTIFICATES_DIR,
                layout::PROOFS_DIR,
            ];
            // Un niveau seulement, et seulement les dossiers du rangement :
            // un autre dossier n'est pas un livrable et n'est pas recopié.
            if rel.as_os_str().is_empty() && known.contains(&name.as_str()) {
                lot_files(root, &rel.join(&name), files)?;
            }
        } else if kind.is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if size > MAX_FILE_BYTES {
                return Err(format!(
                    "{} : fichier trop gros pour un lot",
                    path.display()
                ));
            }
            if files.len() >= MAX_FILES {
                return Err(format!("{} : trop de fichiers pour un lot", root.display()));
            }
            let sha256 = sha256_file_hex(&path).map_err(|e| format!("{} : {e}", path.display()))?;
            let name = rel
                .join(&name)
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            files.push(SourceFile {
                name,
                path,
                sha256,
                signed: false,
            });
        }
    }
    Ok(())
}

/// Lit et vérifie un lot clôturé : signature du manifeste, signature de
/// chaque attestation, même clé partout, aucune attestation manquante,
/// modifiée ou en trop.
pub fn load_lot(dir: &Path) -> Result<SourceLot, String> {
    let root = layout::lot_root(dir);
    let dir = root.as_path();
    let proofs = layout::proofs_dir(dir);
    let Some(manifest_path) = find_manifest(&proofs)? else {
        return Err(format!(
            "{} : aucun manifeste de lot. Seul un lot clôturé peut être regroupé : \
             clôturez-le dans SecMet.",
            dir.display()
        ));
    };
    let text =
        read_json_text(&manifest_path).map_err(|e| format!("{} : {e}", manifest_path.display()))?;
    let signed: SignedManifest = serde_json::from_str(&text)
        .map_err(|e| format!("{} : manifeste illisible ({e})", manifest_path.display()))?;
    manifest::verify_manifest(&signed, &[])
        .map_err(|e| format!("{} : {e}", manifest_path.display()))?;
    // Empreinte des octets vérifiés, par chemin : un fichier signé est
    // haché sur ce qui a été vérifié, et la copie est contrôlée contre
    // cette empreinte (audit de sécurité du 2026-12-07, L2) ; un support
    // qui rend autre chose à la seconde lecture fait échouer l'écriture.
    let mut verified: HashMap<PathBuf, String> = HashMap::new();
    verified.insert(manifest_path.clone(), sha256_hex(text.as_bytes()));

    let mut certificates = Vec::with_capacity(signed.payload.certificates.len());
    for entry in &signed.payload.certificates {
        let path = proofs.join(format!("{}.json", safe_filename(&entry.certificate_id)));
        let text = read_json_text(&path).map_err(|e| {
            format!(
                "{} : certificat {} manquant ({e})",
                dir.display(),
                entry.certificate_id
            )
        })?;
        let envelope: SignedAttestation = serde_json::from_str(&text)
            .map_err(|e| format!("{} : certificat illisible ({e})", path.display()))?;
        sign::verify(&envelope, &[]).map_err(|e| format!("{} : {e}", path.display()))?;
        if envelope.key_id != signed.key_id || envelope.public_key != signed.public_key {
            return Err(format!(
                "{} : signé par une autre clé que le manifeste du lot",
                path.display()
            ));
        }
        certificates.push(envelope);
        verified.insert(path, sha256_hex(text.as_bytes()));
    }
    let problems =
        manifest::reconcile(&signed.payload, &certificates).map_err(|e| e.to_string())?;
    if let Some(first) = problems.first() {
        return Err(format!("{} : {first}", dir.display()));
    }

    let mut files = Vec::new();
    lot_files(dir, Path::new(""), &mut files)?;
    files.sort_by(|a, b| a.name.cmp(&b.name));
    // Fichiers vérifiés ci-dessus (manifeste, attestations) ; la clé
    // publique l'est juste après.
    let mut checked: Vec<PathBuf> = vec![manifest_path.clone()];
    checked.extend(
        signed
            .payload
            .certificates
            .iter()
            .map(|e| proofs.join(format!("{}.json", safe_filename(&e.certificate_id)))),
    );
    for f in &mut files {
        f.signed = checked.contains(&f.path);
        if let Some(sha256) = verified.remove(&f.path) {
            f.sha256 = sha256;
        }
    }
    // La clé publique jointe doit être celle qui a signé le lot : le
    // client l'inscrit dans sa liste de confiance.
    for f in files.iter_mut().filter(|f| {
        f.name
            .rsplit('/')
            .next()
            .is_some_and(|n| n.starts_with("cle-publique-secmet-") && n.ends_with(".pub"))
    }) {
        let text = read_json_text(&f.path).map_err(|e| format!("{} : {e}", f.path.display()))?;
        if !text.trim().eq_ignore_ascii_case(&signed.public_key) {
            return Err(format!(
                "{} : clé publique différente de celle qui a signé le lot",
                f.path.display()
            ));
        }
        f.sha256 = sha256_hex(text.as_bytes());
    }
    for f in files.iter_mut().filter(|f| f.name.ends_with(".pub")) {
        f.signed = f
            .name
            .rsplit('/')
            .next()
            .is_some_and(|n| n.starts_with("cle-publique-secmet-"));
    }
    Ok(SourceLot {
        dir: dir.to_path_buf(),
        manifest: signed,
        certificates,
        files,
    })
}

/// Résultat de la recherche de lots sous un dossier.
#[derive(Debug, Default)]
pub struct Discovered {
    /// Lots clôturés et vérifiés.
    pub lots: Vec<SourceLot>,
    /// Dossiers de lot refusés, avec la raison.
    pub refused: Vec<String>,
}

/// Lots trouvés dans `dir` : le dossier lui-même s'il porte un manifeste
/// (à plat ou dans `preuves/`), sinon ses sous-dossiers directs qui en
/// portent un (la
/// partition SECMET-EXP d'une clé entière). Un sous-dossier de lot
/// (`L-…`, ou rangé en `groupe/`, `preuves/`) sans manifeste est refusé :
/// lot non clôturé ou copie vers l'export interrompue, il manquerait au
/// livrable sans que rien ne le dise (audit de logique du 2026-12-08, M7).
/// Les autres (certificats hors lot `SEC-…`) sont ignorés.
pub fn discover(dir: &Path) -> Discovered {
    let mut out = Discovered::default();
    match lot_manifest(dir) {
        Ok(Some(_)) => {
            match load_lot(dir) {
                Ok(lot) => out.lots.push(lot),
                Err(e) => out.refused.push(e),
            }
            return out;
        }
        Ok(None) => {}
        Err(e) => {
            out.refused.push(e);
            return out;
        }
    }
    let mut subdirs: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect(),
        Err(e) => {
            out.refused.push(format!("{} : {e}", dir.display()));
            return out;
        }
    };
    subdirs.sort();
    for sub in subdirs {
        match lot_manifest(&sub) {
            Ok(Some(_)) => match load_lot(&sub) {
                Ok(lot) => out.lots.push(lot),
                Err(e) => out.refused.push(e),
            },
            Ok(None) if looks_like_lot(&sub) => out.refused.push(format!(
                "{} : dossier de lot sans manifeste (lot non clôturé, ou copie vers l'export \
                 interrompue) : clôturez-le, ou recopiez-le depuis SecMet",
                sub.display()
            )),
            Ok(None) => {}
            Err(e) => out.refused.push(e),
        }
    }
    if out.lots.is_empty() && out.refused.is_empty() {
        out.refused.push(format!(
            "{} : aucun lot clôturé dans ce dossier",
            dir.display()
        ));
    }
    out
}

/// Dossier de lot livré : nommé `L-…`, ou portant le PDF d'un lot
/// (`L-…-lot.pdf`, à plat ou dans `groupe/`). Un dossier de session hors
/// lot (`SEC-…`) est rangé de la même façon (`preuves/`, `groupe/`) mais
/// n'est jamais un lot.
fn looks_like_lot(dir: &Path) -> bool {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.starts_with("SEC-") {
        return false;
    }
    let has_lot_pdf = |d: &Path| {
        fs::read_dir(d).is_ok_and(|entries| {
            entries.flatten().any(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with("L-") && n.ends_with("-lot.pdf")
            })
        })
    };
    name.starts_with("L-") || has_lot_pdf(dir) || has_lot_pdf(&dir.join(layout::GROUPED_DIR))
}

/// Sort d'un certificat dans le regroupement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryStatus {
    /// Compté dans le bilan.
    Counted,
    /// Disque repassé : un autre certificat (`by`) compte à sa place.
    Redone {
        /// `certificate_id` du certificat retenu.
        by: String,
        /// Clé (`key_id`) qui a signé le certificat retenu : deux clés
        /// peuvent tirer le même numéro.
        by_key: String,
    },
}

/// Un certificat du regroupement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Indice du lot dans [`Grouping::lots`].
    pub lot: usize,
    /// Indice du certificat dans le lot.
    pub cert: usize,
    /// Compté ou repassé.
    pub status: EntryStatus,
    /// Disque compté à détruire physiquement : son certificat le dit, ou,
    /// faute de passage réussi, un autre passage du même disque l'a dit
    /// (un nouvel échec n'efface pas un « destruction requise »).
    pub destroy: bool,
}

/// Bilan chiffré.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    /// Disques comptés (un par disque, repassages exclus).
    pub disks: usize,
    /// Comptés et réussis.
    pub success: usize,
    /// Comptés et échoués ou interrompus.
    pub failed: usize,
    /// Disques passés plusieurs fois (un seul passage compté).
    pub redone: usize,
    /// Comptés et à détruire physiquement.
    pub destroy: usize,
    /// Certificats de disques sans numéro de série (aucun dédoublonnage
    /// possible : un disque passé deux fois compte deux fois).
    pub no_serial: usize,
    /// Machines distinctes (voir [`Grouping::machines`]).
    pub machines: usize,
}

/// Regroupement prêt à écrire.
#[derive(Debug, Clone)]
pub struct Grouping {
    /// Lots, du plus ancien au plus récent (ouverture).
    pub lots: Vec<SourceLot>,
    /// Certificats, lot par lot dans l'ordre des manifestes.
    pub entries: Vec<Entry>,
    /// Avertissements (n'empêchent pas le regroupement).
    pub warnings: Vec<String>,
    /// Alertes graves, en rouge dans la fenêtre et le PDF : clés de
    /// signature inconnues, aucune liste de confiance ; la fenêtre y ajoute
    /// les dossiers refusés. La ligne de commande s'arrête sur une alerte,
    /// sauf `--allow-untrusted` ; la fenêtre regroupe quand même.
    pub alerts: Vec<String>,
    /// Clés de signature (`key_id`) absentes de la liste de confiance du
    /// poste : toutes, faute de liste.
    pub untrusted_keys: Vec<String>,
    /// Le poste a une liste de clés de confiance.
    pub has_trust_list: bool,
}

/// Instant d'un certificat pour départager deux passages : fin de
/// l'opération, sinon émission. Format `AAAA-MM-JJ HH:MM:SS` : l'ordre
/// lexical est l'ordre chronologique.
fn instant(a: &SignedAttestation) -> &str {
    a.payload
        .erasure
        .finished_at
        .as_deref()
        .unwrap_or(&a.payload.issued_at)
}

/// Numéros de série de poste qui n'identifient rien (valeurs d'usine des
/// BIOS), en minuscules.
const PLACEHOLDER_SERIALS: &[&str] = &[
    "to be filled by o.e.m.",
    "to be filled by o.e.m",
    "default string",
    "default",
    "system serial number",
    "system serial",
    "chassis serial number",
    "serial number",
    "not specified",
    "not applicable",
    "not available",
    "invalid",
    "unknown",
    "oem",
    "o.e.m.",
    "none",
    "n/a",
    "0123456789",
    "123456789",
];

/// Numéro de série de machine exploitable, ou `None` (vide, valeur d'usine,
/// un seul caractère répété comme `0000000`).
pub fn machine_serial(raw: &str) -> Option<&str> {
    usable_serial(raw)
}

/// Nombre de machines distinctes, une seule règle pour le manifeste du
/// lot, son PDF et le regroupement : une série exploitable compte une fois ;
/// sans série (vide ou valeur d'usine), chaque session d'effacement est une
/// machine (une relance dans la même session ne la compte pas deux fois).
/// `items` : (série de la machine, session).
pub fn count_machines<'a>(items: impl IntoIterator<Item = (&'a str, &'a str)>) -> usize {
    let mut seen = std::collections::HashSet::new();
    items
        .into_iter()
        .filter(|(serial, session)| match usable_serial(serial) {
            Some(serial) => seen.insert(format!("s:{}", serial.to_lowercase())),
            None => seen.insert(format!("e:{session}")),
        })
        .count()
}

/// Numéro de série (machine ou disque) qui identifie quelque chose : ni
/// vide, ni valeur d'usine, ni un seul caractère répété.
pub fn usable_serial(raw: &str) -> Option<&str> {
    let s = raw.trim();
    let lower = s.to_lowercase();
    let mut chars = s.chars();
    let first = chars.next()?;
    if chars.all(|c| c == first) || PLACEHOLDER_SERIALS.contains(&lower.as_str()) {
        return None;
    }
    Some(s)
}

/// Clé de tri « naturel » : les suites de chiffres comparées comme des
/// nombres (`PC-9` avant `PC-10`), le reste sans casse.
fn natural_key(s: &str) -> Vec<(u8, String)> {
    let mut key = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        let digit = c.is_ascii_digit();
        let mut part = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() != digit {
                break;
            }
            part.push(c.to_ascii_lowercase());
            chars.next();
        }
        if digit {
            let trimmed = part.trim_start_matches('0');
            // Longueur d'abord : compare des nombres de toute taille.
            key.push((1, format!("{:0>40}", trimmed)));
        } else {
            key.push((0, part));
        }
    }
    key
}

/// Une machine (portable, poste) du regroupement : ses disques comptés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    /// Constructeur.
    pub manufacturer: String,
    /// Modèle.
    pub model: String,
    /// Numéro de série exploitable, vide sinon (voir [`machine_serial`]).
    pub serial: String,
    /// Indices dans [`Grouping::entries`] des disques comptés.
    pub entries: Vec<usize>,
    /// Lots où elle apparaît, dans l'ordre des lots.
    pub lots: Vec<usize>,
    /// Tous ses disques comptés sont effacés avec succès.
    pub success: bool,
}

/// Clé d'identité d'un disque : modèle et série, sans espaces de bord ni
/// casse ; `None` sans série.
fn disk_key(a: &SignedAttestation) -> Option<(String, String, String)> {
    let serial = usable_serial(&a.payload.disk.serial)?;
    // La machine fait partie de l'identité : deux portables dont les disques
    // annoncent la même série (série générique, pont USB) ne sont pas un
    // repassage, et un échec ne disparaît pas derrière le succès de l'autre.
    // Sans série de machine exploitable (valeur d'usine), le constructeur
    // et le modèle du poste séparent au moins deux modèles différents.
    let bench = &a.payload.bench;
    let machine = match usable_serial(&bench.serial) {
        Some(serial) => serial.to_lowercase(),
        None => format!(
            "?{}|{}",
            bench.manufacturer.trim().to_lowercase(),
            bench.model.trim().to_lowercase()
        ),
    };
    Some((
        a.payload.disk.model.trim().to_lowercase(),
        serial.to_lowercase(),
        machine,
    ))
}

/// Construit le regroupement : contrôle les lots, écarte un lot ajouté deux
/// fois, résout les disques repassés.
///
/// `trusted` : clés de confiance du poste ([`crate::sign::default_trusted_keys`]).
/// Une clé absente de la liste, ou l'absence de liste, est signalée : la
/// signature d'un lot prouve seulement qu'il vient du détenteur de sa clé.
pub fn build(mut lots: Vec<SourceLot>, trusted: &[String]) -> Result<Grouping, String> {
    if lots.is_empty() {
        return Err("aucun lot à regrouper".into());
    }
    let mut warnings = Vec::new();

    // Même lot ajouté deux fois : un seul ; même identifiant (sous la même
    // clé) avec un autre contenu : refus.
    let mut unique: Vec<SourceLot> = Vec::with_capacity(lots.len());
    for lot in lots.drain(..) {
        match unique
            .iter()
            .find(|u| u.key_id() == lot.key_id() && u.lot_id() == lot.lot_id())
        {
            Some(u) if u.manifest.signature == lot.manifest.signature => {
                warnings.push(format!(
                    "lot {} ajouté deux fois ({} et {}) : compté une seule fois",
                    lot.lot_id(),
                    u.dir.display(),
                    lot.dir.display()
                ));
            }
            Some(u) => {
                return Err(format!(
                    "lot {} présent deux fois avec des contenus différents ({} et {})",
                    lot.lot_id(),
                    u.dir.display(),
                    lot.dir.display()
                ));
            }
            None => unique.push(lot),
        }
    }
    let mut lots = unique;
    lots.sort_by(|a, b| {
        a.manifest
            .payload
            .opened_at
            .cmp(&b.manifest.payload.opened_at)
            .then_with(|| a.lot_id().cmp(b.lot_id()))
    });

    // Un certificat ne peut figurer que dans un lot. Un certificat, c'est
    // son numéro sous la clé qui l'a signé : deux clés peuvent tirer le même
    // numéro (audit de sécurité du 2026-12-07, M4 : la collision bloquait
    // tout le regroupement, sans contournement).
    let mut seen: HashMap<(&str, &str), &str> = HashMap::new();
    for lot in &lots {
        for c in &lot.certificates {
            let key = (c.public_key.as_str(), c.payload.certificate_id.as_str());
            if let Some(other) = seen.insert(key, lot.lot_id()) {
                return Err(format!(
                    "certificat {} présent dans deux lots ({other} et {})",
                    c.payload.certificate_id,
                    lot.lot_id()
                ));
            }
        }
    }

    let references: BTreeSet<&str> = lots.iter().map(SourceLot::reference).collect();
    if references.len() > 1 {
        let shown: Vec<String> = references
            .iter()
            .map(|r| {
                if r.is_empty() {
                    "(aucune)".to_string()
                } else {
                    format!("« {r} »")
                }
            })
            .collect();
        warnings.push(format!(
            "références client différentes : {} ; vérifiez que ces lots appartiennent à la même mission",
            shown.join(", ")
        ));
    } else if references.iter().all(|r| r.is_empty()) && lots.len() > 1 {
        warnings.push(
            "aucune référence client : rien ne permet de vérifier que ces lots appartiennent \
             à la même mission"
                .into(),
        );
    }
    let policies: BTreeSet<&str> = lots
        .iter()
        .flat_map(|l| l.certificates.iter())
        .map(|c| c.payload.erasure.policy.as_str())
        .collect();
    if policies.len() > 1 {
        let list: Vec<&str> = policies.into_iter().collect();
        warnings.push(format!(
            "politiques de classement différentes selon les lots : {}",
            list.join(", ")
        ));
    }

    // Disques repassés : le dernier succès compte, sinon le dernier passage.
    let mut groups: HashMap<(String, String, String), Vec<(usize, usize)>> = HashMap::new();
    for (li, lot) in lots.iter().enumerate() {
        for (ci, c) in lot.certificates.iter().enumerate() {
            if let Some(key) = disk_key(c) {
                groups.entry(key).or_default().push((li, ci));
            }
        }
    }
    let mut redone: HashMap<(usize, usize), (String, String)> = HashMap::new();
    let mut inherited_destroy: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut groups: Vec<_> = groups.into_iter().filter(|(_, m)| m.len() > 1).collect();
    groups.sort();
    for (_, members) in &groups {
        let cert = |&(li, ci): &(usize, usize)| &lots[li].certificates[ci];
        let winner = members
            .iter()
            .max_by(|a, b| {
                let (ca, cb) = (cert(a), cert(b));
                let sa = ca.payload.erasure.outcome == Outcome::Success;
                let sb = cb.payload.erasure.outcome == Outcome::Success;
                sa.cmp(&sb).then_with(|| instant(ca).cmp(instant(cb)))
            })
            .copied();
        if let Some(w) = winner {
            let won = cert(&w);
            let by = won.payload.certificate_id.clone();
            let label = format!(
                "disque {} {}",
                won.payload.disk.model.trim(),
                won.payload.disk.serial.trim()
            );
            let destroys = |c: &SignedAttestation| {
                c.payload
                    .erasure
                    .disposition
                    .is_some_and(Disposition::destroy)
            };
            // Un « à détruire » d'un autre passage reste (audit de logique
            // du 2026-12-08, L1) : toujours s'il tient à l'état du support
            // (destruction recommandée après un effacement réussi : un
            // repassage ne le répare pas) ; une destruction requise faute de
            // voie d'effacement, seulement si aucun passage n'a réussi.
            let won_ok = won.payload.erasure.outcome == Outcome::Success;
            if !destroys(won) {
                let kept = members
                    .iter()
                    .find(|m| match cert(m).payload.erasure.disposition {
                        Some(Disposition::DestroyRecommended) => true,
                        Some(Disposition::DestroyRequired) => !won_ok,
                        _ => false,
                    });
                if let Some(d) = kept {
                    inherited_destroy.insert(w);
                    warnings.push(format!(
                        "{label} : le passage {} (lot {}) le déclare à détruire ; le passage \
                         compté {by} (lot {}) ne lève pas ce verdict : il reste compté à détruire",
                        cert(d).payload.certificate_id,
                        lots[d.0].lot_id(),
                        lots[w.0].lot_id()
                    ));
                }
            }
            // Plusieurs succès sous des clés différentes : le plus récent
            // compte, d'après l'horloge de chaque clé (audit de sécurité du
            // 2026-12-07, L5) ; à vérifier si ces horloges divergent.
            let successes: Vec<&(usize, usize)> = members
                .iter()
                .filter(|m| cert(m).payload.erasure.outcome == Outcome::Success)
                .collect();
            if successes.iter().any(|m| cert(m).key_id != won.key_id) {
                let list: Vec<String> = successes
                    .iter()
                    .map(|m| {
                        let c = cert(m);
                        format!(
                            "{} (lot {}, clé {}, {})",
                            c.payload.certificate_id,
                            lots[m.0].lot_id(),
                            c.key_id,
                            instant(c)
                        )
                    })
                    .collect();
                warnings.push(format!(
                    "{label} : effacé avec succès sous plusieurs clés ({}) ; {by} est compté, le \
                     plus récent d'après l'horloge de chaque clé",
                    list.join(", ")
                ));
            }
            for m in members.iter().filter(|m| **m != w) {
                redone.insert(*m, (by.clone(), won.key_id.clone()));
                // Un échec effacé du bilan se dit, avec la clé si elle change.
                let lost = cert(m);
                if lost.payload.erasure.outcome != Outcome::Success
                    && won.payload.erasure.outcome == Outcome::Success
                {
                    let mut text = format!(
                        "disque {} {} : l'échec {} (lot {}) est remplacé par le succès {} (lot {})",
                        lost.payload.disk.model.trim(),
                        lost.payload.disk.serial.trim(),
                        lost.payload.certificate_id,
                        lots[m.0].lot_id(),
                        by,
                        lots[w.0].lot_id()
                    );
                    if lost.key_id != won.key_id {
                        text.push_str(&format!(
                            ", signé par une autre clé ({} au lieu de {})",
                            won.key_id, lost.key_id
                        ));
                    }
                    if lost.payload.erasure.disposition == Some(Disposition::DestroyRequired) {
                        text.push_str(
                            " ; cet échec déclarait le disque à détruire (aucune voie \
                             d'effacement) : vérifiez ce qui a changé",
                        );
                    }
                    warnings.push(text);
                }
            }
        }
    }

    let entries = lots
        .iter()
        .enumerate()
        .flat_map(|(li, lot)| (0..lot.certificates.len()).map(move |ci| (li, ci)))
        .map(|(li, ci)| {
            let counted = !redone.contains_key(&(li, ci));
            let own = lots[li].certificates[ci]
                .payload
                .erasure
                .disposition
                .is_some_and(Disposition::destroy);
            Entry {
                lot: li,
                cert: ci,
                status: match redone.get(&(li, ci)) {
                    Some((by, by_key)) => EntryStatus::Redone {
                        by: by.clone(),
                        by_key: by_key.clone(),
                    },
                    None => EntryStatus::Counted,
                },
                destroy: counted && (own || inherited_destroy.contains(&(li, ci))),
            }
        })
        .collect();
    // Confiance : chaque clé doit être dans la liste du poste.
    let has_trust_list = !trusted.is_empty();
    let mut untrusted_keys: Vec<String> = Vec::new();
    for lot in &lots {
        let m = &lot.manifest;
        if !crate::sign::is_trusted(trusted, &m.key_id, &m.public_key)
            && !untrusted_keys.contains(&m.key_id)
        {
            untrusted_keys.push(m.key_id.clone());
        }
    }
    let mut alerts = Vec::new();
    if !has_trust_list {
        alerts.push(
            "aucune clé de confiance enregistrée sur ce poste (fichier trusted-keys) : rien ne \
             garantit que ces lots viennent de vos clés SecMet"
                .into(),
        );
    } else {
        for key in &untrusted_keys {
            let ids: Vec<&str> = lots
                .iter()
                .filter(|l| l.key_id() == key)
                .map(SourceLot::lot_id)
                .collect();
            alerts.push(format!(
                "clé de signature {key} inconnue (absente de la liste de confiance) : lots {}",
                ids.join(", ")
            ));
        }
    }
    let grouping = Grouping {
        lots,
        entries,
        warnings,
        alerts,
        untrusted_keys,
        has_trust_list,
    };
    let no_serial = grouping.totals().no_serial;
    let mut grouping = grouping;
    if no_serial > 0 {
        grouping.warnings.push(if no_serial == 1 {
            "1 certificat porte un disque sans numéro de série exploitable : un éventuel \
             repassage ne peut pas être repéré"
                .into()
        } else {
            format!(
                "{no_serial} certificats portent un disque sans numéro de série exploitable : un \
                 éventuel repassage ne peut pas être repéré (un disque passé deux fois compte \
                 deux fois)"
            )
        });
    }
    Ok(grouping)
}

impl Grouping {
    /// Certificat d'une entrée.
    pub fn certificate(&self, e: &Entry) -> &SignedAttestation {
        &self.lots[e.lot].certificates[e.cert]
    }

    /// Bilan chiffré.
    pub fn totals(&self) -> Totals {
        let mut t = Totals::default();
        for e in &self.entries {
            let a = &self.certificate(e).payload;
            if usable_serial(&a.disk.serial).is_none() {
                t.no_serial += 1;
            }
            if e.status != EntryStatus::Counted {
                continue;
            }
            t.disks += 1;
            if a.erasure.outcome == Outcome::Success {
                t.success += 1;
            } else {
                t.failed += 1;
            }
            if e.destroy {
                t.destroy += 1;
            }
        }
        // Disques repassés : chacun compte une fois, quel que soit le
        // nombre de passages.
        t.redone = self
            .entries
            .iter()
            .filter_map(|e| match &e.status {
                EntryStatus::Redone { by, by_key } => Some((by_key.as_str(), by.as_str())),
                EntryStatus::Counted => None,
            })
            .collect::<BTreeSet<_>>()
            .len();
        t.machines = self.machines().len();
        t
    }

    /// Machines du regroupement, triées par numéro de série (les machines
    /// sans numéro exploitable à la fin) : une liste à comparer à
    /// l'inventaire pour repérer un portable oublié. Une machine est
    /// reconnue à son numéro de série (constructeur et modèle compris),
    /// même repassée sur une autre clé ; sans numéro, à sa session dans
    /// son lot. Seuls les disques comptés sont rattachés (un disque repassé
    /// l'est à la machine du passage retenu).
    pub fn machines(&self) -> Vec<Machine> {
        let mut index: HashMap<(String, String, String), usize> = HashMap::new();
        let mut machines: Vec<Machine> = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if e.status != EntryStatus::Counted {
                continue;
            }
            let a = &self.certificate(e).payload;
            let serial = machine_serial(&a.bench.serial).unwrap_or_default();
            let key = if serial.is_empty() {
                (format!("#{}", e.lot), a.session_id.clone(), String::new())
            } else {
                (
                    a.bench.manufacturer.trim().to_lowercase(),
                    a.bench.model.trim().to_lowercase(),
                    serial.to_lowercase(),
                )
            };
            let ok = a.erasure.outcome == Outcome::Success;
            let m = *index.entry(key).or_insert_with(|| {
                machines.push(Machine {
                    manufacturer: a.bench.manufacturer.trim().to_string(),
                    model: a.bench.model.trim().to_string(),
                    serial: serial.to_string(),
                    entries: Vec::new(),
                    lots: Vec::new(),
                    success: true,
                });
                machines.len() - 1
            });
            let machine = &mut machines[m];
            machine.entries.push(i);
            if !machine.lots.contains(&e.lot) {
                machine.lots.push(e.lot);
            }
            machine.success &= ok;
        }
        machines.sort_by(|a, b| {
            (a.serial.is_empty(), natural_key(&a.serial))
                .cmp(&(b.serial.is_empty(), natural_key(&b.serial)))
        });
        machines
    }

    /// Clés de signature distinctes.
    pub fn key_ids(&self) -> Vec<&str> {
        let set: BTreeSet<&str> = self.lots.iter().map(SourceLot::key_id).collect();
        set.into_iter().collect()
    }

    /// Opérateurs distincts (ouverture des lots).
    pub fn operators(&self) -> Vec<&str> {
        let set: BTreeSet<&str> = self
            .lots
            .iter()
            .map(|l| l.manifest.payload.operator.trim())
            .collect();
        set.into_iter().collect()
    }

    /// Référence client commune (vide si absente ou différente selon les
    /// lots).
    pub fn reference(&self) -> String {
        let set: BTreeSet<&str> = self.lots.iter().map(SourceLot::reference).collect();
        if set.len() == 1 {
            set.into_iter().next().unwrap_or_default().to_string()
        } else {
            String::new()
        }
    }

    /// Première et dernière opération (`AAAA-MM-JJ HH:MM:SS`).
    pub fn period(&self) -> Option<(String, String)> {
        let certs = self.lots.iter().flat_map(|l| l.certificates.iter());
        let start = certs
            .clone()
            .filter_map(|c| {
                c.payload
                    .erasure
                    .started_at
                    .clone()
                    .or_else(|| Some(c.payload.issued_at.clone()))
            })
            .min()?;
        let end = certs.map(|c| instant(c).to_string()).max()?;
        Some((start, end))
    }

    /// Identifiant du regroupement : `R-AAAAMMJJ-XXXXXX`, la date de
    /// génération et une empreinte des manifestes regroupés (le même jeu
    /// de lots donne le même identifiant).
    pub fn id(&self, generated_at: &str) -> String {
        let date: String = generated_at
            .chars()
            .filter(char::is_ascii_digit)
            .take(8)
            .collect();
        let mut signatures: Vec<&str> = self
            .lots
            .iter()
            .map(|l| l.manifest.signature.as_str())
            .collect();
        signatures.sort_unstable();
        let digest = sha256_hex(signatures.join("\n").as_bytes());
        format!(
            "R-{date}-{}",
            digest.get(..6).unwrap_or_default().to_uppercase()
        )
    }

    /// Chemin relatif d'un fichier source dans le regroupement.
    pub fn source_path(&self, lot: usize, file: &SourceFile) -> String {
        let l = &self.lots[lot];
        format!(
            "{SOURCES_DIR}/{}/{}/{}",
            safe_filename(l.key_id()),
            safe_filename(l.lot_id()),
            file.name
        )
    }
}

/// Index JSON du regroupement (non signé) : ce que contient le dossier,
/// pour une relecture automatique.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    /// Version du format.
    pub version: u32,
    /// Identifiant du regroupement.
    pub grouping_id: String,
    /// Génération, `AAAA-MM-JJ HH:MM:SS`.
    pub generated_at: String,
    /// Logiciel qui a regroupé.
    pub software: String,
    /// Toujours `false` en phase 1 : la preuve est dans les lots.
    pub signed: bool,
    /// Lots regroupés.
    pub lots: Vec<IndexLot>,
    /// Certificats.
    pub entries: Vec<IndexEntry>,
    /// Avertissements affichés au regroupement.
    pub warnings: Vec<String>,
}

/// Lot dans l'index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexLot {
    /// Identifiant du lot.
    pub lot_id: String,
    /// Clé qui a signé le lot.
    pub key_id: String,
    /// Référence client.
    pub reference: String,
    /// Opérateur.
    pub operator: String,
    /// Clôture.
    pub closed_at: String,
    /// SHA-256 du fichier manifeste.
    pub manifest_sha256: String,
    /// Fichiers recopiés : chemin relatif et SHA-256.
    pub files: Vec<IndexFile>,
}

/// Fichier recopié.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexFile {
    /// Chemin relatif au dossier du regroupement.
    pub path: String,
    /// SHA-256.
    pub sha256: String,
    /// Couvert par la signature du lot et vérifié (manifeste, attestations,
    /// clé publique) ; `false` : copie de lecture (PDF), non garantie.
    #[serde(default)]
    pub signed: bool,
}

/// Certificat dans l'index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    /// Identifiant du certificat.
    pub certificate_id: String,
    /// Lot.
    pub lot_id: String,
    /// Numéro de série du disque.
    pub disk_serial: String,
    /// Numéro de série de la machine (poste ou portable), tel que signé.
    #[serde(default)]
    pub machine_serial: String,
    /// Constructeur et modèle de la machine.
    #[serde(default)]
    pub machine_model: String,
    /// `counted` ou `redone`.
    pub status: String,
    /// Pour un disque repassé : certificat retenu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
    /// Clé qui a signé le certificat retenu (deux clés peuvent tirer le
    /// même numéro).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by_key: Option<String>,
    /// Disque compté à détruire physiquement (voir [`Entry::destroy`]).
    #[serde(default)]
    pub destroy: bool,
}

impl Grouping {
    /// Index du regroupement.
    pub fn index(&self, generated_at: &str, software: &str) -> Index {
        Index {
            version: INDEX_VERSION,
            grouping_id: self.id(generated_at),
            generated_at: generated_at.to_string(),
            software: software.to_string(),
            signed: false,
            lots: self
                .lots
                .iter()
                .enumerate()
                .map(|(li, l)| IndexLot {
                    lot_id: l.lot_id().to_string(),
                    key_id: l.key_id().to_string(),
                    reference: l.reference().to_string(),
                    operator: l.manifest.payload.operator.clone(),
                    closed_at: l.manifest.payload.closed_at.clone(),
                    manifest_sha256: l
                        .files
                        .iter()
                        // Le manifeste vérifié (signé), pas une copie à plat
                        // laissée par un ancien export.
                        .find(|f| f.signed && f.name.ends_with(MANIFEST_SUFFIX))
                        .map(|f| f.sha256.clone())
                        .unwrap_or_default(),
                    files: l
                        .files
                        .iter()
                        .map(|f| IndexFile {
                            path: self.source_path(li, f),
                            sha256: f.sha256.clone(),
                            signed: f.signed,
                        })
                        .collect(),
                })
                .collect(),
            entries: self
                .entries
                .iter()
                .map(|e| {
                    let a = &self.certificate(e).payload;
                    let (status, replaced_by, replaced_by_key) = match &e.status {
                        EntryStatus::Counted => ("counted", None, None),
                        EntryStatus::Redone { by, by_key } => {
                            ("redone", Some(by.clone()), Some(by_key.clone()))
                        }
                    };
                    IndexEntry {
                        certificate_id: a.certificate_id.clone(),
                        lot_id: self.lots[e.lot].lot_id().to_string(),
                        disk_serial: a.disk.serial.clone(),
                        machine_serial: a.bench.serial.trim().to_string(),
                        machine_model: machine_label(&a.bench.manufacturer, &a.bench.model),
                        status: status.to_string(),
                        replaced_by,
                        replaced_by_key,
                        destroy: e.destroy,
                    }
                })
                .collect(),
            warnings: self.alerts.iter().chain(&self.warnings).cloned().collect(),
        }
    }
}

/// « Constructeur Modèle », sans répéter le constructeur s'il ouvre déjà
/// le modèle, en entier ou par ses initiales (« Hewlett-Packard » +
/// « HP EliteBook 840 » → « HP EliteBook 840 »).
pub fn machine_label(manufacturer: &str, model: &str) -> String {
    let (maker, model) = (manufacturer.trim(), model.trim());
    let initials: String = maker
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .collect::<String>()
        .to_lowercase();
    let first_word = model
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase();
    if maker.is_empty()
        || model.to_lowercase().starts_with(&maker.to_lowercase())
        || (initials.len() > 1 && first_word == initials)
    {
        model.to_string()
    } else if model.is_empty() {
        maker.to_string()
    } else {
        format!("{maker} {model}")
    }
}

/// Ce qui a été écrit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// Dossier du regroupement.
    pub dir: PathBuf,
    /// PDF de synthèse.
    pub pdf: PathBuf,
    /// Index JSON.
    pub index: PathBuf,
}

/// Écrit le regroupement dans `<parent>/<id>/` : fichiers d'origine
/// recopiés (empreinte contrôlée après copie), index JSON, PDF de synthèse.
/// Le dossier est d'abord construit sous un nom temporaire puis renommé :
/// il est complet ou absent. Refuse d'écraser un regroupement existant.
pub fn write(
    grouping: &Grouping,
    parent: &Path,
    generated_at: &str,
    software: &str,
    pdf_bytes: impl FnOnce(&Index) -> crate::Result<Vec<u8>>,
) -> Result<Written, String> {
    let id = grouping.id(generated_at);
    let dir = parent.join(&id);
    if dir.exists() {
        return Err(format!(
            "{} existe déjà : ces lots ont déjà été regroupés ici",
            dir.display()
        ));
    }
    let tmp = parent.join(format!(".{id}.tmp"));
    if tmp.exists() {
        fs::remove_dir_all(&tmp).map_err(|e| format!("{} : {e}", tmp.display()))?;
    }
    let result = (|| -> Result<(), String> {
        for (li, lot) in grouping.lots.iter().enumerate() {
            for file in &lot.files {
                let target = tmp.join(grouping.source_path(li, file));
                if let Some(p) = target.parent() {
                    fs::create_dir_all(p).map_err(|e| format!("{} : {e}", p.display()))?;
                }
                fs::copy(&file.path, &target)
                    .map_err(|e| format!("{} : {e}", file.path.display()))?;
                let copied =
                    sha256_file_hex(&target).map_err(|e| format!("{} : {e}", target.display()))?;
                if copied != file.sha256 {
                    return Err(format!(
                        "{} : la copie diffère de l'original (support défaillant, ou fichier modifié pendant le regroupement)",
                        file.path.display()
                    ));
                }
            }
        }
        let index = grouping.index(generated_at, software);
        let json = serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?;
        fs::write(tmp.join(format!("{id}.json")), json)
            .map_err(|e| format!("{} : {e}", tmp.display()))?;
        let pdf = pdf_bytes(&index).map_err(|e| e.to_string())?;
        fs::write(tmp.join(format!("{id}.pdf")), pdf)
            .map_err(|e| format!("{} : {e}", tmp.display()))?;
        fs::rename(&tmp, &dir).map_err(|e| format!("{} : {e}", dir.display()))
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    Ok(Written {
        pdf: dir.join(format!("{id}.pdf")),
        index: dir.join(format!("{id}.json")),
        dir,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use crate::manifest::{entry_for, sign_manifest, LotManifest};
    use crate::model::tests::sample;
    use crate::sign::SigningIdentity;

    /// Clés de confiance des lots d'essai (graines 1 à 5).
    pub fn trust() -> Vec<String> {
        (1u8..=5)
            .map(|seed| SigningIdentity::from_seed(&[seed; 32]).public_key_hex())
            .collect()
    }

    /// Écrit un lot clôturé de `disks` (série, succès, fin) signé par la
    /// clé `seed` dans `root/<lot_id>/`, comme la clôture de SecMet.
    pub fn write_lot(
        root: &Path,
        seed: u8,
        lot_id: &str,
        reference: &str,
        disks: &[(&str, bool, &str)],
    ) -> PathBuf {
        write_lot_tagged(root, seed, lot_id, reference, disks, lot_id)
    }

    /// [`write_lot`], numéros de certificat formés sur `tag` au lieu de
    /// l'identifiant du lot (deux clés qui tirent les mêmes numéros).
    pub fn write_lot_tagged(
        root: &Path,
        seed: u8,
        lot_id: &str,
        reference: &str,
        disks: &[(&str, bool, &str)],
        tag: &str,
    ) -> PathBuf {
        write_lot_edited(root, seed, lot_id, reference, disks, tag, |_, _| {})
    }

    /// [`write_lot_tagged`], chaque attestation retouchée par `edit`
    /// (indice du disque) avant signature.
    pub fn write_lot_edited(
        root: &Path,
        seed: u8,
        lot_id: &str,
        reference: &str,
        disks: &[(&str, bool, &str)],
        tag: &str,
        edit: impl Fn(usize, &mut crate::model::Attestation),
    ) -> PathBuf {
        let identity = SigningIdentity::from_seed(&[seed; 32]);
        let dir = root.join(lot_id);
        // Rangé comme la clôture de SecMet : groupe/, certificats/, preuves/.
        let put = |name: &str, bytes: &[u8]| {
            let path = dir.join(layout::place(name));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        };
        let mut signed = Vec::new();
        for (i, (serial, ok, finished)) in disks.iter().enumerate() {
            let mut a = sample();
            a.certificate_id = format!("SEC-{tag}-{i}-sda");
            a.session_id = format!("SEC-{tag}-{i}");
            a.disk.serial = (*serial).into();
            a.bench.serial = format!("PC-{serial}");
            a.erasure.finished_at = Some((*finished).into());
            a.issued_at = (*finished).into();
            if !ok {
                a.erasure.outcome = Outcome::Failed;
                a.erasure.nist_level = crate::model::NistLevel::NotClassified;
            }
            edit(i, &mut a);
            let env = identity.sign(&a).unwrap();
            put(
                &format!("{}.json", safe_filename(&a.certificate_id)),
                serde_json::to_string_pretty(&env).unwrap().as_bytes(),
            );
            put(&format!("{}.pdf", a.session_id), b"%PDF session");
            signed.push(env);
        }
        put(&format!("{lot_id}-lot.pdf"), b"%PDF lot");
        let payload = LotManifest {
            version: manifest::SCHEMA_VERSION,
            lot_id: lot_id.into(),
            operator: "Hugo".into(),
            reference: reference.into(),
            opened_at: format!("2026-11-26 0{seed}:00:00"),
            closed_at: "2026-11-26 18:00:00".into(),
            software: "secmet 0.5.1".into(),
            machines: disks.len() as u32,
            certificates: signed.iter().map(|s| entry_for(s).unwrap()).collect(),
            journal_sha256: "0".repeat(64),
        };
        let m = sign_manifest(&identity, &payload).unwrap();
        put(
            &format!("{lot_id}{MANIFEST_SUFFIX}"),
            serde_json::to_string_pretty(&m).unwrap().as_bytes(),
        );
        put(
            &format!("cle-publique-secmet-{}.pub", identity.key_id()),
            identity.public_key_hex().as_bytes(),
        );
        dir
    }

    /// Range un lot à plat, comme les livrables d'avant `groupe/`,
    /// `certificats/`, `preuves/`.
    pub fn flatten(dir: &Path) {
        for sub in [
            layout::GROUPED_DIR,
            layout::CERTIFICATES_DIR,
            layout::PROOFS_DIR,
        ] {
            for entry in fs::read_dir(dir.join(sub)).unwrap().flatten() {
                fs::rename(entry.path(), dir.join(entry.file_name())).unwrap();
            }
            fs::remove_dir(dir.join(sub)).unwrap();
        }
    }

    #[test]
    fn a_closed_lot_loads_and_tampering_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = write_lot(
            tmp.path(),
            1,
            "L-A",
            "Client X",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let lot = load_lot(&dir).unwrap();
        assert_eq!(lot.lot_id(), "L-A");
        assert_eq!(lot.certificates.len(), 1);
        // Manifeste, PDF du lot, attestation, PDF de session, clé publique.
        assert_eq!(lot.files.len(), 5);
        // Signés et vérifiés : manifeste, attestation, clé publique ; les PDF
        // sont des copies de lecture.
        for f in &lot.files {
            assert_eq!(f.signed, !f.name.ends_with(".pdf"), "{}", f.name);
        }
        // Un PDF modifié ne fait pas refuser le lot (rien ne le couvre)
        // mais reste marqué non signé, dans l'index aussi.
        let pdf = dir.join("groupe").join("L-A-lot.pdf");
        fs::write(&pdf, b"%PDF autre contenu").unwrap();
        let lot = load_lot(&dir).unwrap();
        let g = build(vec![lot], &trust()).unwrap();
        let index = g.index("2026-12-04 10:00:00", "test");
        let file = index.lots[0]
            .files
            .iter()
            .find(|f| f.path.ends_with("L-A-lot.pdf"))
            .unwrap();
        assert!(!file.signed);
        assert!(index.lots[0]
            .files
            .iter()
            .any(|f| f.signed && f.path.ends_with(MANIFEST_SUFFIX)));

        // Attestation modifiée : signature invalide.
        let cert = dir.join("preuves").join("SEC-L-A-0-sda.json");
        let text = fs::read_to_string(&cert).unwrap();
        fs::write(&cert, text.replace("\"S1\"", "\"S2\"")).unwrap();
        assert!(load_lot(&dir).is_err());
        // Attestation retirée.
        fs::remove_file(&cert).unwrap();
        assert!(load_lot(&dir).unwrap_err().contains("manquant"));
    }

    #[test]
    fn a_flat_lot_from_before_the_folders_still_loads() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = write_lot(
            tmp.path(),
            1,
            "L-A",
            "X",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let tidy = load_lot(&dir).unwrap();
        assert!(tidy
            .files
            .iter()
            .any(|f| f.name == "preuves/L-A-manifest.json"));
        assert!(tidy.files.iter().any(|f| f.name == "groupe/L-A-lot.pdf"));
        // Le sous-dossier preuves/ désigné directement : le même lot.
        let via_proofs = load_lot(&dir.join("preuves")).unwrap();
        assert_eq!(via_proofs.dir, dir);
        assert_eq!(via_proofs.files.len(), tidy.files.len());
        flatten(&dir);
        let flat = load_lot(&dir).unwrap();
        assert_eq!(flat.files.len(), 5);
        assert!(flat.files.iter().any(|f| f.name == "L-A-manifest.json"));
        // Même lot à plat et rangé : même manifeste, compté une fois.
        let g = build(vec![flat, tidy], &trust()).unwrap();
        assert_eq!(g.lots.len(), 1);
        assert_eq!(discover(tmp.path()).lots.len(), 1);
    }

    #[test]
    fn an_open_lot_or_a_plain_folder_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("L-OPEN");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SEC-1-sda.json"), b"{}").unwrap();
        assert!(load_lot(&dir).unwrap_err().contains("clôturé"));
        let found = discover(tmp.path());
        assert!(found.lots.is_empty());
        assert_eq!(found.refused.len(), 1);
    }

    #[test]
    fn discover_takes_a_whole_export_partition() {
        let tmp = tempfile::tempdir().unwrap();
        write_lot(
            tmp.path(),
            1,
            "L-A",
            "X",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        write_lot(
            tmp.path(),
            1,
            "L-B",
            "X",
            &[("S2", true, "2026-11-26 11:00:00")],
        );
        // Certificat hors lot : ignoré.
        fs::create_dir_all(tmp.path().join("SEC-20261126-ZZZZ")).unwrap();
        let found = discover(tmp.path());
        assert_eq!(found.lots.len(), 2);
        assert!(found.refused.is_empty());
        // Le dossier d'un lot donné directement.
        assert_eq!(discover(&tmp.path().join("L-A")).lots.len(), 1);
    }

    /// Audit de logique du 2026-12-08, M7 : un lot dont la copie vers
    /// l'export s'est arrêtée avant le manifeste n'est pas oublié en silence.
    #[test]
    fn a_lot_folder_without_its_manifest_is_refused_not_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        write_lot(
            tmp.path(),
            1,
            "L-A",
            "X",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let b = write_lot(
            tmp.path(),
            1,
            "L-B",
            "X",
            &[("S2", true, "2026-11-26 11:00:00")],
        );
        fs::remove_file(b.join(layout::place(&format!("L-B{MANIFEST_SUFFIX}")))).unwrap();
        // Session hors lot, rangée comme SecMet la livre : jamais refusée.
        let session = tmp.path().join("SEC-20261126-ZZZZZZZZ");
        for name in [
            "SEC-20261126-ZZZZZZZZ-sda.json",
            "SEC-20261126-ZZZZZZZZ-sda.pdf",
            "SEC-20261126-ZZZZZZZZ.pdf",
        ] {
            let path = session.join(layout::place(name));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        assert!(session.join(layout::PROOFS_DIR).is_dir());
        // Lot renommé à la main : reconnu à son PDF de lot.
        let renamed = tmp.path().join("mission-42");
        fs::create_dir_all(renamed.join(layout::GROUPED_DIR)).unwrap();
        fs::write(
            renamed.join(layout::GROUPED_DIR).join("L-C-lot.pdf"),
            b"%PDF",
        )
        .unwrap();
        let found = discover(tmp.path());
        assert_eq!(found.lots.len(), 1);
        assert_eq!(found.refused.len(), 2, "{:?}", found.refused);
        assert!(found.refused[0].contains("L-B"));
        assert!(found.refused[0].contains("sans manifeste"));
        assert!(found.refused[1].contains("mission-42"));
    }

    /// Audit de logique du 2026-12-08, L1 : un nouvel échec n'efface pas un
    /// « destruction requise » ; le disque se lit dans l'index.
    #[test]
    fn a_later_failure_keeps_an_earlier_destroy_verdict() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot_edited(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[("S1", false, "2026-11-26 10:00:00")],
            "L-A",
            |_, a| a.erasure.disposition = Some(Disposition::DestroyRequired),
        );
        let b = write_lot_edited(
            tmp.path(),
            2,
            "L-B",
            "M",
            &[("S1", false, "2026-11-26 14:00:00")],
            "L-B",
            |_, a| {
                a.bench.serial = "PC-S1".into();
                a.erasure.disposition = Some(Disposition::Retry);
            },
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        let t = g.totals();
        assert_eq!((t.disks, t.failed, t.destroy, t.redone), (1, 1, 1, 1));
        assert!(
            g.warnings
                .iter()
                .any(|w| w.contains("reste compté à détruire")),
            "{:?}",
            g.warnings
        );
        let index = g.index("2026-11-27 09:00:00", "test");
        let counted: Vec<_> = index
            .entries
            .iter()
            .filter(|e| e.status == "counted")
            .collect();
        assert_eq!(counted.len(), 1);
        assert!(counted[0].destroy);
    }

    /// Une destruction recommandée (état du support) survit à un repassage
    /// réussi ; une destruction requise remplacée par un succès se signale.
    #[test]
    fn a_destroy_recommendation_survives_a_later_success() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot_edited(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[
                ("S1", true, "2026-11-26 10:00:00"),
                ("S2", false, "2026-11-26 10:30:00"),
                ("S2", true, "2026-11-26 11:00:00"),
            ],
            "L-A",
            |i, a| {
                a.erasure.disposition = Some(match i {
                    0 => Disposition::DestroyRecommended,
                    1 => Disposition::DestroyRequired,
                    _ => Disposition::Reusable,
                })
            },
        );
        let b = write_lot_edited(
            tmp.path(),
            1,
            "L-B",
            "M",
            &[("S1", true, "2026-11-26 14:00:00")],
            "L-B",
            |_, a| a.erasure.disposition = Some(Disposition::Reusable),
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        let t = g.totals();
        assert_eq!((t.disks, t.success, t.destroy, t.redone), (2, 2, 1, 2));
        assert!(g
            .warnings
            .iter()
            .any(|w| w.contains("reste compté à détruire")));
        assert!(
            g.warnings
                .iter()
                .any(|w| w.contains("déclarait le disque à détruire")),
            "{:?}",
            g.warnings
        );
    }

    /// Deux disques repassés dont les certificats retenus portent le même
    /// numéro sous deux clés : deux disques repassés.
    #[test]
    fn redone_disks_are_told_apart_by_their_key() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot_tagged(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[
                ("S1", false, "2026-11-26 10:00:00"),
                ("S1", true, "2026-11-26 11:00:00"),
            ],
            "X",
        );
        let b = write_lot_tagged(
            tmp.path(),
            2,
            "L-B",
            "M",
            &[
                ("S2", false, "2026-11-26 10:00:00"),
                ("S2", true, "2026-11-26 11:00:00"),
            ],
            "X",
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        assert_eq!(g.totals().redone, 2);
        let index = g.index("2026-11-27 09:00:00", "test");
        let keys: BTreeSet<_> = index
            .entries
            .iter()
            .filter_map(|e| e.replaced_by_key.clone())
            .collect();
        assert_eq!(keys.len(), 2);
    }

    /// Audit de sécurité du 2026-12-07, L5 : deux succès sous deux clés,
    /// départagés par leurs horloges, se signalent.
    #[test]
    fn two_successes_under_two_keys_warn() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let b = write_lot(
            tmp.path(),
            2,
            "L-B",
            "M",
            &[("S1", true, "2026-11-26 14:00:00")],
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        assert_eq!(g.totals().redone, 1);
        assert!(
            g.warnings.iter().any(
                |w| w.contains("sous plusieurs clés") && w.contains("SEC-L-B-0-sda est compté")
            ),
            "{:?}",
            g.warnings
        );
    }

    /// Un disque passé trois fois est un disque repassé, pas deux.
    #[test]
    fn a_disk_passed_three_times_is_one_redone_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[
                ("S1", false, "2026-11-26 10:00:00"),
                ("S1", false, "2026-11-26 11:00:00"),
                ("S1", true, "2026-11-26 12:00:00"),
            ],
        );
        let g = build(vec![load_lot(&a).unwrap()], &trust()).unwrap();
        let t = g.totals();
        assert_eq!((t.disks, t.success, t.redone), (1, 1, 1));
    }

    /// Audit de sécurité du 2026-12-07, L2 : un fichier signé est haché sur
    /// ce qui a été vérifié ; un support qui rend autre chose ensuite fait
    /// échouer l'écriture.
    #[test]
    fn the_verified_bytes_are_the_ones_written() {
        let src = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let a = write_lot(
            src.path(),
            1,
            "L-A",
            "M",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let lot = load_lot(&a).unwrap();
        let cert = a.join(layout::place("SEC-L-A-0-sda.json"));
        let original = fs::read(&cert).unwrap();
        // Le support rend autre chose à la seconde lecture.
        fs::write(&cert, b"{\"falsifie\": true}").unwrap();
        let g = build(vec![lot], &trust()).unwrap();
        let file = g.lots[0]
            .files
            .iter()
            .find(|f| f.name.ends_with("SEC-L-A-0-sda.json"))
            .unwrap();
        assert!(file.signed);
        assert_eq!(file.sha256, sha256_hex(&original));
        let err = write(&g, out.path(), "2026-11-27 09:00:00", "test", |_| {
            Ok(b"%PDF".to_vec())
        })
        .unwrap_err();
        assert!(err.contains("la copie diffère"), "{err}");
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    }

    #[test]
    fn machines_are_listed_by_serial_and_a_redone_laptop_is_one_machine() {
        let tmp = tempfile::tempdir().unwrap();
        // PC-S1 échoue sur la clé 1, réussit sur la clé 2 ; PC-S2 et PC-S3.
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "Mission",
            &[
                ("S3", true, "2026-11-26 09:00:00"),
                ("S1", false, "2026-11-26 10:00:00"),
            ],
        );
        let b = write_lot(
            tmp.path(),
            2,
            "L-B",
            "Mission",
            &[
                ("S1", true, "2026-11-26 14:00:00"),
                ("S2", true, "2026-11-26 14:30:00"),
            ],
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        let machines = g.machines();
        let serials: Vec<&str> = machines.iter().map(|m| m.serial.as_str()).collect();
        assert_eq!(serials, ["PC-S1", "PC-S2", "PC-S3"]);
        // Le portable repassé : une machine, rattachée au passage retenu.
        assert_eq!(machines[0].entries.len(), 1);
        assert_eq!(machines[0].lots, [1]);
        assert!(machines[0].success);
        assert_eq!(g.totals().machines, 3);
        assert_eq!(
            machine_label("Dell Inc.", "OptiPlex 7090"),
            "Dell Inc. OptiPlex 7090"
        );
        assert_eq!(
            machine_label("LENOVO", "Lenovo ThinkPad T14"),
            "Lenovo ThinkPad T14"
        );
        assert_eq!(
            machine_label("Hewlett-Packard", "HP EliteBook Folio 1020 G1"),
            "HP EliteBook Folio 1020 G1"
        );
        assert_eq!(
            machine_label("HP", "HP EliteBook 1030 G1"),
            "HP EliteBook 1030 G1"
        );
        let index = g.index("2026-11-27 10:00:00", "test");
        assert!(index
            .entries
            .iter()
            .all(|e| e.machine_serial.starts_with("PC-")));
    }

    #[test]
    fn factory_serials_do_not_identify_a_machine() {
        for raw in [
            "",
            "  ",
            "To Be Filled By O.E.M.",
            "Default string",
            "0000000",
            "Not Available",
            "INVALID",
            "OEM",
            "System Serial",
        ] {
            assert_eq!(machine_serial(raw), None, "{raw:?}");
        }
        assert_eq!(machine_serial(" 5CG1234XYZ "), Some("5CG1234XYZ"));
        let mut serials = ["PC-10", "pc-9", "PC-1", "PC-B2"];
        serials.sort_by_key(|s| natural_key(s));
        assert_eq!(serials, ["PC-1", "pc-9", "PC-10", "PC-B2"]);
    }

    #[test]
    fn machines_are_counted_the_same_way_everywhere() {
        // Deux sessions sur la même vraie série : une machine ; deux
        // sessions sans série ou avec une valeur d'usine : deux machines ;
        // une relance dans la même session : toujours une.
        assert_eq!(count_machines([("5CG1", "SEC-1"), ("5cg1", "SEC-2")]), 1);
        assert_eq!(
            count_machines([
                ("To Be Filled By O.E.M.", "SEC-1"),
                ("To Be Filled By O.E.M.", "SEC-2"),
                ("", "SEC-3"),
                ("", "SEC-3"),
            ]),
            3
        );
    }

    #[test]
    fn two_factory_serial_machines_are_not_merged_through_their_disks() {
        let tmp = tempfile::tempdir().unwrap();
        // Même modèle et même série de disque, sur deux postes d'usine de
        // modèles différents : l'échec du premier reste un échec.
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[("S1", false, "2026-11-26 10:00:00")],
        );
        let b = write_lot(
            tmp.path(),
            1,
            "L-B",
            "M",
            &[("S1", true, "2026-11-26 11:00:00")],
        );
        let mut la = load_lot(&a).unwrap();
        la.certificates[0].payload.bench.serial = "Default string".into();
        la.certificates[0].payload.bench.model = "Board A".into();
        let mut lb = load_lot(&b).unwrap();
        lb.certificates[0].payload.bench.serial = "To Be Filled By O.E.M.".into();
        lb.certificates[0].payload.bench.model = "Board B".into();
        let g = build(vec![la, lb], &trust()).unwrap();
        let t = g.totals();
        assert_eq!((t.disks, t.failed, t.redone), (2, 1, 0));
    }

    #[test]
    fn redone_disk_counts_once_last_success_wins() {
        let tmp = tempfile::tempdir().unwrap();
        // Clé 1 : S1 échoue à 10 h ; clé 2 : S1 réussit à 14 h.
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "Mission",
            &[
                ("S1", false, "2026-11-26 10:00:00"),
                ("S2", true, "2026-11-26 10:30:00"),
            ],
        );
        let b = write_lot(
            tmp.path(),
            2,
            "L-B",
            "Mission",
            &[
                ("S1", true, "2026-11-26 14:00:00"),
                ("S3", true, "2026-11-26 14:30:00"),
            ],
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        let t = g.totals();
        assert_eq!(t.disks, 3);
        assert_eq!(t.success, 3);
        assert_eq!(t.failed, 0);
        assert_eq!(t.redone, 1);
        let redone = g
            .entries
            .iter()
            .find(|e| e.status != EntryStatus::Counted)
            .unwrap();
        assert_eq!(
            g.certificate(redone).payload.certificate_id,
            "SEC-L-A-0-sda"
        );
        assert_eq!(
            redone.status,
            EntryStatus::Redone {
                by: "SEC-L-B-0-sda".into(),
                by_key: g.lots[1].key_id().into(),
            }
        );
        assert_eq!(g.key_ids().len(), 2);
        assert_eq!(g.reference(), "Mission");
        // L'échec remplacé se dit, avec le changement de clé.
        assert_eq!(g.warnings.len(), 1, "{:?}", g.warnings);
        assert!(g.warnings[0].contains("l'échec SEC-L-A-0-sda (lot L-A) est remplacé"));
        assert!(g.warnings[0].contains("autre clé"));
        assert!(g.untrusted_keys.is_empty());
    }

    #[test]
    fn unknown_keys_and_a_missing_trust_list_are_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let b = write_lot(
            tmp.path(),
            2,
            "L-B",
            "M",
            &[("S2", true, "2026-11-26 11:00:00")],
        );
        let lots = || vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()];
        // Seule la clé 1 est de confiance : la clé 2 est signalée.
        let only_one = vec![SigningIdentity::from_seed(&[1; 32]).key_id()];
        let g = build(lots(), &only_one).unwrap();
        assert!(g.has_trust_list);
        assert_eq!(g.untrusted_keys, [lots()[1].key_id().to_string()]);
        assert!(g
            .alerts
            .iter()
            .any(|w| w.contains("inconnue") && w.contains("L-B")));
        // Aucune liste : tout est inconnu, et c'est dit.
        let g = build(lots(), &[]).unwrap();
        assert!(!g.has_trust_list);
        assert_eq!(g.untrusted_keys.len(), 2);
        assert!(g
            .alerts
            .iter()
            .any(|w| w.contains("aucune clé de confiance")));
    }

    #[test]
    fn the_same_disk_serial_on_two_laptops_is_not_a_redo() {
        let tmp = tempfile::tempdir().unwrap();
        // Même série de disque (générique), machines différentes (PC-…
        // dérivé de la série par write_lot : on la force ici).
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[("S1", false, "2026-11-26 10:00:00")],
        );
        let b = write_lot(
            tmp.path(),
            1,
            "L-B",
            "M",
            &[("S1", true, "2026-11-26 11:00:00")],
        );
        let mut la = load_lot(&a).unwrap();
        la.certificates[0].payload.bench.serial = "5CGAAAA".into();
        let mut lb = load_lot(&b).unwrap();
        lb.certificates[0].payload.bench.serial = "5CGBBBB".into();
        let g = build(vec![la, lb], &trust()).unwrap();
        let t = g.totals();
        assert_eq!((t.disks, t.failed, t.redone), (2, 1, 0));
        // Série d'usine : jamais dédoublonnée.
        let c = write_lot(
            tmp.path(),
            1,
            "L-C",
            "M",
            &[("0000000000", false, "2026-11-26 10:00:00")],
        );
        let d = write_lot(
            tmp.path(),
            1,
            "L-D",
            "M",
            &[("0000000000", true, "2026-11-26 11:00:00")],
        );
        let g = build(vec![load_lot(&c).unwrap(), load_lot(&d).unwrap()], &trust()).unwrap();
        let t = g.totals();
        assert_eq!((t.failed, t.redone, t.no_serial), (1, 0, 2));
    }

    #[test]
    fn a_symlink_or_a_foreign_public_key_refuses_the_lot() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = write_lot(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let secret = tmp.path().join("secret");
        fs::create_dir_all(&secret).unwrap();
        fs::write(secret.join("attestation-key.hex"), b"00").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&secret, dir.join("certificats").join("x")).unwrap();
            assert!(load_lot(&dir).unwrap_err().contains("lien symbolique"));
            fs::remove_file(dir.join("certificats").join("x")).unwrap();
            std::os::unix::fs::symlink(
                secret.join("attestation-key.hex"),
                dir.join("preuves").join("k.json"),
            )
            .unwrap();
            assert!(load_lot(&dir).unwrap_err().contains("lien symbolique"));
            fs::remove_file(dir.join("preuves").join("k.json")).unwrap();
        }
        // Un dossier inconnu n'est pas recopié.
        fs::create_dir_all(dir.join("autre")).unwrap();
        fs::write(dir.join("autre").join("x.txt"), b"x").unwrap();
        let lot = load_lot(&dir).unwrap();
        assert!(lot.files.iter().all(|f| !f.name.starts_with("autre/")));
        // Clé publique jointe qui n'est pas celle du lot.
        let pubfile = fs::read_dir(dir.join("preuves"))
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().ends_with(".pub"))
            .unwrap()
            .path();
        fs::write(
            &pubfile,
            SigningIdentity::from_seed(&[9; 32]).public_key_hex(),
        )
        .unwrap();
        assert!(load_lot(&dir)
            .unwrap_err()
            .contains("clé publique différente"));
    }

    #[test]
    fn a_later_failure_does_not_beat_an_earlier_success() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let b = write_lot(
            tmp.path(),
            2,
            "L-B",
            "M",
            &[("S1", false, "2026-11-26 15:00:00")],
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        let counted: Vec<_> = g
            .entries
            .iter()
            .filter(|e| e.status == EntryStatus::Counted)
            .collect();
        assert_eq!(counted.len(), 1);
        assert_eq!(
            g.certificate(counted[0]).payload.certificate_id,
            "SEC-L-A-0-sda"
        );
        assert_eq!(g.totals().failed, 0);
    }

    #[test]
    fn same_lot_twice_counts_once_but_conflicting_copies_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "M",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&a).unwrap()], &trust()).unwrap();
        assert_eq!(g.lots.len(), 1);
        assert_eq!(g.warnings.len(), 1);
        // Même identifiant, même clé, autre contenu.
        let other = tempfile::tempdir().unwrap();
        let b = write_lot(
            other.path(),
            1,
            "L-A",
            "M",
            &[("S9", true, "2026-11-26 11:00:00")],
        );
        assert!(
            build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust())
                .unwrap_err()
                .contains("contenus différents")
        );
    }

    /// Même numéro de certificat tiré par deux clés : deux certificats
    /// distincts, regroupés (M4) ; le même certificat dans deux lots d'une
    /// même clé reste refusé.
    #[test]
    fn the_same_certificate_number_under_two_keys_is_not_a_duplicate() {
        let tmp = tempfile::tempdir().unwrap();
        let disks = [("S1", true, "2026-11-26 10:00:00")];
        let a = write_lot_tagged(tmp.path(), 1, "L-A", "M", &disks, "X");
        let b = write_lot_tagged(
            tmp.path(),
            2,
            "L-B",
            "M",
            &[("S2", true, "2026-11-26 11:00:00")],
            "X",
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        assert_eq!(g.lots.len(), 2);

        let c = write_lot_tagged(tmp.path(), 1, "L-C", "M", &disks, "X");
        assert!(
            build(vec![load_lot(&a).unwrap(), load_lot(&c).unwrap()], &trust())
                .unwrap_err()
                .contains("présent dans deux lots")
        );
    }

    #[test]
    fn different_references_warn() {
        let tmp = tempfile::tempdir().unwrap();
        let a = write_lot(
            tmp.path(),
            1,
            "L-A",
            "Client X",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let b = write_lot(
            tmp.path(),
            2,
            "L-B",
            "Client Y",
            &[("S2", true, "2026-11-26 11:00:00")],
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        assert!(g.warnings[0].contains("références client différentes"));
        assert_eq!(g.reference(), "");
    }

    #[test]
    fn write_copies_sources_verbatim_and_refuses_to_overwrite() {
        let src = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let a = write_lot(
            src.path(),
            1,
            "L-A",
            "M",
            &[("S1", true, "2026-11-26 10:00:00")],
        );
        let b = write_lot(
            src.path(),
            2,
            "L-B",
            "M",
            &[("S2", true, "2026-11-26 11:00:00")],
        );
        let g = build(vec![load_lot(&a).unwrap(), load_lot(&b).unwrap()], &trust()).unwrap();
        let w = write(
            &g,
            out.path(),
            "2026-11-27 09:00:00",
            "secmet-consolidate 0.5.1",
            |_| Ok(b"%PDF".to_vec()),
        )
        .unwrap();
        assert!(w.pdf.is_file());
        assert!(w
            .dir
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("R-20261127-"));
        // Les sources recopiées restent des lots valides.
        let key_dir = w
            .dir
            .join(SOURCES_DIR)
            .join(safe_filename(g.lots[0].key_id()));
        let reloaded = load_lot(&key_dir.join("L-A")).unwrap();
        assert_eq!(reloaded.files, {
            let mut f = g.lots[0].files.clone();
            for (x, y) in f.iter_mut().zip(&reloaded.files) {
                x.path = y.path.clone();
            }
            f
        });
        let index: Index = serde_json::from_str(&fs::read_to_string(&w.index).unwrap()).unwrap();
        assert!(!index.signed);
        assert_eq!(index.lots.len(), 2);
        assert_eq!(index.entries.len(), 2);
        // Aucun dossier temporaire laissé, pas d'écrasement.
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
        assert!(write(&g, out.path(), "2026-11-27 09:00:00", "x", |_| Ok(
            Vec::new()
        ))
        .unwrap_err()
        .contains("existe déjà"));
        // Échec du rendu : rien n'est laissé.
        let out2 = tempfile::tempdir().unwrap();
        assert!(write(&g, out2.path(), "2026-11-27 09:00:00", "x", |_| Err(
            crate::AttestError::Invalid("rendu".into())
        ))
        .is_err());
        assert_eq!(fs::read_dir(out2.path()).unwrap().count(), 0);
    }
}

#[cfg(test)]
mod fixture {
    #![allow(clippy::unwrap_used)]
    use super::tests::write_lot;

    /// Lots d'essai pour l'interface : `SECMET_LOT_FIXTURE=<dossier>
    /// cargo test -p secmet-attest fixture -- --ignored`. Deux « clés »,
    /// un portable repassé de l'une sur l'autre.
    #[test]
    #[ignore = "écrit des lots d'essai dans SECMET_LOT_FIXTURE"]
    fn fixture() {
        let Some(root) = std::env::var_os("SECMET_LOT_FIXTURE") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        let disks1: Vec<String> = (0..20).map(|i| format!("PF1A{i:04}")).collect();
        let mut d1: Vec<(&str, bool, &str)> = disks1
            .iter()
            .map(|s| (s.as_str(), true, "2026-11-26 10:00:00"))
            .collect();
        d1[3].1 = false;
        write_lot(&root.join("cle1"), 1, "L-20261126-AB12", "Mission 42", &d1);
        let disks2: Vec<String> = (0..20).map(|i| format!("PF2B{i:04}")).collect();
        let mut d2: Vec<(&str, bool, &str)> = disks2
            .iter()
            .map(|s| (s.as_str(), true, "2026-11-26 15:00:00"))
            .collect();
        d2[0].0 = "PF1A0003";
        write_lot(&root.join("cle2"), 2, "L-20261126-CD34", "Mission 42", &d2);
    }
}
