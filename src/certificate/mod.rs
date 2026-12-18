//! Certificat PDF d'effacement et rapport de session.
//!
//! La session mémorise, pour chaque disque, l'identité relue par le helper au
//! démarrage de l'opération et le `JobReport` final (méthode, catégorie NIST,
//! seed des canaris, échantillons, signatures résiduelles). Le certificat est
//! signé et rendu par `secmet-attest` ; aucun outil externe n'est relancé.

mod labels;
mod pdf;

pub use labels::{
    disposition_label, disposition_label_in, guidances_label, media_label, method_label,
    pdf_result_from_success_flag, pdf_result_label, reasons_label,
};
pub(crate) use pdf::{
    create_signing_key, pdf_lang, render_pdf_bundle_in, signing_identity,
    signing_key_needs_operator, signing_public_key_hex,
};
pub use pdf::{open_folder, open_pdf};

use crate::app_identity::{CERT_ID_PREFIX, PKG_NAME};
use crate::disk::Disk;
use crate::helper_client::{self, HostInfo, JobReport, Outcome};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

static SESSION: OnceLock<Mutex<Option<SessionReport>>> = OnceLock::new();

fn session_mutex() -> &'static Mutex<Option<SessionReport>> {
    SESSION.get_or_init(|| Mutex::new(None))
}

/// Mode de génération du certificat PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificatePdfMode {
    /// Une page par disque, un JSON signé par disque.
    PerDisk,
    /// Un certificat lot (synthèse + une page par disque), plus un JSON de lot.
    Grouped,
}

/// Le banc (inventaire fourni par le helper).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct BenchRecord {
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub serial: String,
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub cpu: String,
    #[serde(default)]
    pub memory_bytes: u64,
    #[serde(default)]
    pub kernel: String,
    #[serde(default)]
    pub bios: String,
}

impl From<HostInfo> for BenchRecord {
    fn from(h: HostInfo) -> Self {
        Self {
            manufacturer: h.manufacturer,
            model: h.model,
            serial: h.serial,
            hostname: h.hostname,
            cpu: h.cpu,
            memory_bytes: h.memory_bytes,
            kernel: h.kernel,
            bios: h.bios,
        }
    }
}

/// Ce que le helper a rapporté à la fin du job.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct JobOutcomeRecord {
    /// `success`, `failed`, `cancelled`.
    pub outcome: String,
    /// Code stable de la méthode réussie (ou dernière tentée).
    pub method_code: String,
    /// Libellé humain.
    pub method_label: String,
    /// `Purge`, `Clear`, vide si aucune catégorie.
    pub nist_level: String,
    pub policy: String,
    /// Seed de session (hex) des canaris et motifs.
    pub seed: String,
    /// Blocs relus à la validation.
    pub samples: u32,
    /// Anomalies à la validation.
    pub anomalies: u32,
    #[serde(default)]
    pub residual_signatures: Vec<String>,
    /// Étapes tentées (primaire + replis).
    pub steps_tried: u32,
    pub seconds: u64,
    /// Détail de la dernière étape.
    #[serde(default)]
    pub detail: String,
    /// La dernière étape portait sur tout le contrôleur NVMe.
    #[serde(default)]
    pub whole_controller: bool,
    /// Sort du support (`reusable`, `destroy_recommended`, `destroy_required`,
    /// `retry`) ; vide pour un enregistrement antérieur.
    #[serde(default)]
    pub disposition: String,
    /// Raisons du sort (codes stables du moteur).
    #[serde(default)]
    pub disposition_reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskOperationRecord {
    pub disk_name: String,
    pub device_path: String,
    pub media_type: String,
    pub model: String,
    pub serial_number: String,
    #[serde(default)]
    pub firmware: String,
    #[serde(default)]
    pub transport: String,
    pub capacity: String,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    pub erase_method: String,
    pub tool_version: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub result_label: String,
    pub technical_log_path: Option<String>,
    #[serde(default)]
    pub verify_status: String,
    #[serde(default)]
    pub is_usb: bool,
    #[serde(default)]
    pub disk_kind: String,
    #[serde(default)]
    pub job: Option<JobOutcomeRecord>,
    /// Racine de l'hôte rattachée à un disque local lors de l'inventaire
    /// (`Some(false)` : média live ou ZFS, réserve sur le certificat).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_traced: Option<bool>,
    /// Contrôleur NVMe à plusieurs namespaces : réserve sur le certificat si
    /// l'étape exécutée n'a couvert que le namespace ouvert.
    #[serde(default)]
    pub nvme_multiple_namespaces: bool,
    /// Passage du disque dans la session (1 au premier lancement, puis 2,
    /// 3… à chaque relance) : chaque passage a son propre certificat.
    #[serde(default, skip_serializing_if = "is_first_attempt")]
    pub attempt: u32,
    /// Le disque a refusé la mesure de ses zones cachées (HPA/DCO/AMA) :
    /// réserve sur le certificat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden_area_unchecked: bool,
}

fn is_first_attempt(attempt: &u32) -> bool {
    *attempt <= 1
}

impl DiskOperationRecord {
    pub fn is_finished(&self) -> bool {
        self.finished_at.is_some()
    }

    pub fn is_success(&self) -> bool {
        self.result_label == "Succès"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionReport {
    pub certificate_id: String,
    pub session_started_at: String,
    pub session_finished_at: Option<String>,
    /// `secmet 0.2.0`.
    #[serde(default)]
    pub software: String,
    #[serde(default)]
    pub bench: BenchRecord,
    pub session_log_path: Option<String>,
    pub disks: Vec<DiskOperationRecord>,
}

/// Crée `path` (et ses parents) en `0700` : journaux, rapports et
/// certificats portent numéros de série et seed de session.
pub(crate) fn create_private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    match fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
    {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn logs_dir() -> PathBuf {
    let path = crate::paths::logs_dir();
    let _ = create_private_dir(&path);
    path
}

pub fn certificates_dir() -> PathBuf {
    // Lot actif (annexe M) : les certificats vont dans son dossier ; sinon
    // le dossier visible du poste (ou `logs/certificates` sur la clé).
    let path = match crate::lot::active_dir() {
        Some(lot) => lot.join("certificates"),
        None => crate::paths::certificates_dir(),
    };
    let _ = create_private_dir(&path);
    path
}

/// Écrit `bytes` dans un fichier `0600`.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

pub(crate) fn software_line() -> String {
    format!("{PKG_NAME} {APP_VERSION}")
}

pub(crate) fn new_certificate_id() -> String {
    let date = crate::clock::now().format("%Y%m%d");
    format!(
        "{CERT_ID_PREFIX}-{}-{}",
        date,
        crate::lot::random_id_suffix()
    )
}

/// Numéro du certificat d'un disque : session et nœud, plus le passage à
/// partir du deuxième. Une relance ne réécrit donc jamais le certificat
/// d'un passage déjà enregistré.
pub(crate) fn disk_certificate_id(session_id: &str, disk_name: &str, attempt: u32) -> String {
    if attempt <= 1 {
        format!("{session_id}-{disk_name}")
    } else {
        format!("{session_id}-{disk_name}-{attempt}")
    }
}

pub(crate) fn lot_certificate_id(session_id: &str) -> String {
    format!("{}-lot", session_id)
}

pub fn pdf_filename_grouped(session_id: &str) -> String {
    pdf_filename(&lot_certificate_id(session_id))
}

pub(crate) fn pdf_filename(certificate_id: &str) -> String {
    let safe: String = certificate_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{}.pdf", safe)
}

fn now_stamp() -> String {
    crate::clock::stamp()
}

pub fn clear_session() {
    discard_progress();
    if let Ok(mut guard) = session_mutex().lock() {
        *guard = None;
    }
}

// ── Progression écrite sur le disque ────────────────────────────────────────
//
// La session ne vivait qu'en mémoire jusqu'à la fin du dernier disque d'un
// lancement : un plantage ou une coupure pendant le sixième disque faisait
// perdre les cinq résultats déjà obtenus (audit technique du 2026-12-15,
// point 2). Elle est désormais écrite (fsync) à la fin de chaque disque,
// dans le dossier des sessions, et relue au démarrage suivant :
// - hors lot, les disques terminés reviennent dans la session et le
//   certificat peut être généré ;
// - dans un lot, l'entrée restée « en cours » est conclue avec leurs
//   certificats (`ui::lot_ui`).
// Le fichier disparaît quand les résultats sont à l'abri (entrée du lot
// conclue) ou abandonnés par l'opérateur (Rafraîchir, nouvelle session,
// fermeture de SecMet).

const PROGRESS_PREFIX: &str = "session_progress_";

/// Dossier des sessions : celui du lot actif, sinon les journaux du poste.
/// Sans création (les tests et l'abandon ne doivent rien créer).
fn sessions_dir() -> PathBuf {
    crate::lot::active_dir()
        .map(|d| d.join(crate::lot::SESSIONS_DIR))
        .unwrap_or_else(crate::paths::logs_dir)
}

fn progress_path_in(dir: &Path, session_id: &str) -> PathBuf {
    dir.join(format!(
        "{PROGRESS_PREFIX}{}.json",
        secmet_attest::export::safe_filename(session_id)
    ))
}

/// Écrit la session en cours sur le disque (fichier complet ou absent,
/// `fsync` du fichier et du dossier). À appeler à la fin de chaque disque.
pub fn save_progress() -> Result<(), String> {
    match current_session() {
        Some(session) => save_progress_in(&sessions_dir(), &session),
        None => Ok(()),
    }
}

pub(crate) fn save_progress_in(dir: &Path, session: &SessionReport) -> Result<(), String> {
    create_private_dir(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let json = serde_json::to_vec_pretty(session).map_err(|e| e.to_string())?;
    crate::lot::write_atomic_sync(&progress_path_in(dir, &session.certificate_id), &json)
}

/// Retire la progression de la session en cours : ses résultats sont à
/// l'abri (lot) ou abandonnés par l'opérateur.
pub fn discard_progress() {
    if let Some(session) = current_session() {
        discard_progress_in(&sessions_dir(), &session.certificate_id);
    }
}

pub(crate) fn discard_progress_in(dir: &Path, session_id: &str) {
    let _ = fs::remove_file(progress_path_in(dir, session_id));
}

/// Progression laissée dans `dir` par la session `session_id` (plantage,
/// coupure), réduite à ses disques terminés ; `None` s'il n'y en a aucun
/// ou si le fichier ne se lit pas comme la session demandée.
pub(crate) fn interrupted_session_in(dir: &Path, session_id: &str) -> Option<SessionReport> {
    let text = fs::read_to_string(progress_path_in(dir, session_id)).ok()?;
    let mut session: SessionReport = serde_json::from_str(&text).ok()?;
    if session.certificate_id != session_id {
        return None;
    }
    session.disks.retain(DiskOperationRecord::is_finished);
    (!session.disks.is_empty()).then_some(session)
}

/// Au démarrage, hors lot : reprend la session la plus récente restée sur
/// le disque avec des disques terminés. Elle redevient la session en cours
/// (certificat générable) ; les progressions plus anciennes ou vides sont
/// retirées. Retourne le nombre de disques retrouvés.
pub fn restore_interrupted_session() -> Option<usize> {
    let session = take_interrupted_session_from(&crate::paths::logs_dir())?;
    let count = session.disks.len();
    if let Ok(mut guard) = session_mutex().lock() {
        *guard = Some(session);
    }
    Some(count)
}

/// Session à reprendre dans `dir` (voir [`restore_interrupted_session`]),
/// sans toucher à la session en mémoire.
pub(crate) fn take_interrupted_session_from(dir: &Path) -> Option<SessionReport> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(PROGRESS_PREFIX) && name.ends_with(".json")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    let mut restored = None;
    while let Some((_, path)) = found.pop() {
        let session = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<SessionReport>(&text).ok())
            .map(|mut s| {
                s.disks.retain(DiskOperationRecord::is_finished);
                s
            })
            .filter(|s| !s.disks.is_empty() && progress_path_in(dir, &s.certificate_id) == path);
        match session {
            Some(session) if restored.is_none() => restored = Some(session),
            // Plus ancienne, vide ou illisible : rien à en tirer.
            _ => {
                let _ = fs::remove_file(&path);
            }
        }
    }
    let mut session = restored?;
    if session.session_finished_at.is_none() {
        session.session_finished_at = Some(now_stamp());
    }
    // Réécrite sans les disques inachevés : un second plantage avant le
    // certificat retrouve le même état.
    let _ = save_progress_in(dir, &session);
    Some(session)
}

/// Réinitialise les enregistrements pour un nouvel essai sur les disques indiqués.
/// Prépare la session pour un lancement : créée si absente, sinon les
/// disques déjà connus sont remis à zéro et les nouveaux ajoutés. Un disque
/// lancé sans « Rafraîchir » après une première passe figure ainsi toujours
/// dans le certificat.
///
/// Exception : relancer un disque déjà effacé **avec succès** dans cette
/// session (fenêtre reconstruite par un changement de langue, par exemple)
/// ouvre une nouvelle session. Garder la même aurait redonné le même
/// identifiant de certificat à une seconde opération et écrasé le PDF et
/// l'attestation de la première.
pub fn ensure_session_for_disks(disks: &[Disk]) {
    let names: Vec<String> = disks.iter().map(|d| d.name.clone()).collect();
    let fresh = current_session()
        .is_none_or(|s| relaunches_a_success(&s, &names) || reuses_a_name(&s, disks));
    if fresh {
        begin_session_from_disks(disks);
        return;
    }
    reset_disks_for_retry(&names);
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            for disk in disks {
                if !session.disks.iter().any(|d| d.disk_name == disk.name) {
                    session.disks.push(record_from_disk(disk));
                }
            }
        }
    }
}

/// Un des disques à lancer porte le nom d'un autre disque déjà passé dans
/// `session` (disque débranché, un autre a pris son nœud) : garder la
/// session aurait remplacé l'enregistrement et le certificat du premier.
fn reuses_a_name(session: &SessionReport, disks: &[Disk]) -> bool {
    disks.iter().any(|disk| {
        session.disks.iter().any(|rec| {
            rec.disk_name == disk.name && rec.started_at.is_some() && !same_identity(rec, disk)
        })
    })
}

/// Même disque : numéro de série (s'il est connu des deux côtés), modèle
/// et taille.
fn same_identity(rec: &DiskOperationRecord, disk: &Disk) -> bool {
    let known = |s: &str| {
        let s = s.trim();
        (!s.is_empty() && s != "Non disponible").then(|| s.to_string())
    };
    if let (Some(a), Some(b)) = (known(&rec.serial_number), known(&disk.serial)) {
        if a != b {
            return false;
        }
    }
    let size = (disk.size_bytes > 0).then_some(disk.size_bytes);
    if rec.size_bytes.is_some() && size.is_some() && rec.size_bytes != size {
        return false;
    }
    rec.model.trim() == disk.model.trim()
}

/// Un des disques à lancer a déjà réussi dans `session`.
fn relaunches_a_success(session: &SessionReport, disk_names: &[String]) -> bool {
    session
        .disks
        .iter()
        .any(|d| d.is_success() && disk_names.contains(&d.disk_name))
}

pub fn reset_disks_for_retry(disk_names: &[String]) {
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            for name in disk_names {
                if let Some(rec) = session.disks.iter_mut().find(|d| d.disk_name == *name) {
                    if rec.started_at.is_some() {
                        rec.attempt = rec.attempt.max(1) + 1;
                    }
                    rec.started_at = None;
                    rec.finished_at = None;
                    rec.result_label.clear();
                    rec.technical_log_path = None;
                    rec.job = None;
                    rec.verify_status.clear();
                }
            }
            session.session_finished_at = None;
        }
    }
}

pub fn attach_session_log(path: String) {
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            session.session_log_path = Some(path);
        }
    }
}

fn record_from_disk(disk: &Disk) -> DiskOperationRecord {
    DiskOperationRecord {
        disk_name: disk.name.clone(),
        device_path: disk.path.clone(),
        media_type: media_label(disk.kind, disk.is_usb),
        model: disk.model.clone(),
        serial_number: if disk.serial.is_empty() {
            "Non disponible".to_string()
        } else {
            disk.serial.clone()
        },
        firmware: disk.firmware.clone(),
        transport: disk.transport.clone(),
        capacity: disk.size.clone(),
        size_bytes: (disk.size_bytes > 0).then_some(disk.size_bytes),
        erase_method: disk.plan_description(),
        tool_version: software_line(),
        started_at: None,
        finished_at: None,
        result_label: String::new(),
        technical_log_path: None,
        verify_status: String::new(),
        is_usb: disk.is_usb,
        disk_kind: disk.kind.label().to_string(),
        job: None,
        root_traced: disk.root_traced,
        nvme_multiple_namespaces: disk.nvme_multiple_namespaces,
        attempt: 1,
        hidden_area_unchecked: disk.hidden_area_unchecked(),
    }
}

/// Démarre une session d'effacement (disques sélectionnés). Le banc est
/// relevé par le helper (DMI lisible seulement par root).
pub fn begin_session_from_disks(disks: &[Disk]) {
    let bench = helper_client::current()
        .and_then(|h| helper_client::host_info(&h).ok())
        .map(BenchRecord::from)
        .unwrap_or_default();
    let report = SessionReport {
        certificate_id: new_certificate_id(),
        session_started_at: now_stamp(),
        session_finished_at: None,
        software: software_line(),
        bench,
        session_log_path: None,
        disks: disks.iter().map(record_from_disk).collect(),
    };
    // Une session précédente est remplacée : sa progression part avec elle.
    discard_progress();
    if let Ok(mut guard) = session_mutex().lock() {
        *guard = Some(report);
    }
}

/// Enregistre le début d'un disque avec son identité la plus fraîche.
pub fn mark_disk_started(disk_name: &str, disk: &Disk) {
    let now = now_stamp();
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            if let Some(rec) = session.disks.iter_mut().find(|d| d.disk_name == disk_name) {
                let fresh = record_from_disk(disk);
                let technical_log_path = rec.technical_log_path.take();
                *rec = DiskOperationRecord {
                    started_at: Some(now),
                    technical_log_path,
                    attempt: rec.attempt.max(1),
                    ..fresh
                };
            }
        }
    }
}

/// Lancement abandonné avant toute action sur le disque (disque échangé
/// sous le même nom) : l'enregistrement est retiré, aucun certificat ne
/// sera produit à son nom pour ce lancement.
pub fn forget_disk_start(disk_name: &str) {
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            session
                .disks
                .retain(|d| d.disk_name != disk_name || d.is_finished());
        }
    }
}

/// Résumé d'un `JobReport` pour la session et le certificat.
pub fn job_outcome_record(report: &JobReport) -> JobOutcomeRecord {
    let last = report.steps.last();
    let success = report.outcome == Outcome::Success;
    let method_code = report
        .method
        .clone()
        .or_else(|| last.map(|s| s.method.clone()))
        .unwrap_or_default();
    let validation = last.and_then(|s| s.validation.as_ref());
    JobOutcomeRecord {
        outcome: match report.outcome {
            Outcome::Success => "success",
            Outcome::Failed => "failed",
            Outcome::Cancelled => "cancelled",
        }
        .to_string(),
        method_label: method_label(&method_code),
        method_code,
        nist_level: if success {
            report.achieved_level.clone().unwrap_or_default()
        } else {
            String::new()
        },
        policy: report.policy.clone(),
        seed: report.seed.clone(),
        samples: validation.map(|v| v.checked as u32).unwrap_or(0),
        anomalies: validation.map(|v| v.anomalies as u32).unwrap_or(0),
        residual_signatures: last.map(|s| s.signatures.clone()).unwrap_or_default(),
        steps_tried: report.steps.len() as u32,
        seconds: report.seconds,
        detail: last.map(|s| s.detail.clone()).unwrap_or_default(),
        whole_controller: last.is_some_and(|s| s.whole_controller),
        disposition: report.disposition.clone(),
        disposition_reasons: report.disposition_reasons.clone(),
    }
}

/// Enregistre la fin d'un job (succès, échec ou interruption).
pub fn finish_disk_job(disk_name: &str, report: &JobReport) {
    let now = now_stamp();
    let job = job_outcome_record(report);
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            if let Some(rec) = session.disks.iter_mut().find(|d| d.disk_name == disk_name) {
                rec.finished_at = Some(now);
                rec.result_label = pdf_result_from_success_flag(job.outcome == "success");
                rec.erase_method = job.method_label.clone();
                rec.job = Some(job);
            }
        }
    }
}

/// Le job n'a pas pu être lancé (refus, blocage, liaison perdue) : sort
/// `retry`, sans raison.
pub fn finish_disk_failed(disk_name: &str, reason: &str) {
    finish_disk_unrunnable(disk_name, reason, "retry", &[]);
}

/// Le job n'a pas pu être lancé ; `disposition` et `reasons` : sort du
/// support décidé d'après le verdict du moteur (`secmet_core::disposition`).
pub fn finish_disk_unrunnable(
    disk_name: &str,
    reason: &str,
    disposition: &str,
    reasons: &[String],
) {
    let now = now_stamp();
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            if let Some(rec) = session.disks.iter_mut().find(|d| d.disk_name == disk_name) {
                rec.finished_at = Some(now);
                rec.result_label = pdf_result_from_success_flag(false);
                rec.job = Some(JobOutcomeRecord {
                    outcome: "failed".into(),
                    detail: reason.to_string(),
                    disposition: disposition.to_string(),
                    disposition_reasons: reasons.to_vec(),
                    ..JobOutcomeRecord::default()
                });
            }
        }
    }
}

/// Décision de l'opérateur : le disque sort du circuit de réemploi
/// (`destroy_required`, raison `reason_code`), quel que soit l'état enregistré.
pub fn condemn_disk(disk_name: &str, reason_code: &str) {
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            if let Some(rec) = session.disks.iter_mut().find(|d| d.disk_name == disk_name) {
                if rec.finished_at.is_none() {
                    rec.finished_at = Some(now_stamp());
                }
                rec.result_label = pdf_result_from_success_flag(false);
                let job = rec.job.get_or_insert_with(|| JobOutcomeRecord {
                    outcome: "failed".into(),
                    ..JobOutcomeRecord::default()
                });
                job.disposition = "destroy_required".to_string();
                if !job.disposition_reasons.iter().any(|r| r == reason_code) {
                    job.disposition_reasons.push(reason_code.to_string());
                }
            }
        }
    }
}

pub fn finalize_session() -> Option<PathBuf> {
    let mut path_out = None;
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            session.session_finished_at = Some(now_stamp());
            let mut path = crate::lot::active_dir()
                .map(|d| d.join(crate::lot::SESSIONS_DIR))
                .unwrap_or_else(logs_dir);
            let _ = create_private_dir(&path);
            path.push(format!(
                "session_report_{}.json",
                crate::clock::now().format("%Y%m%d_%H%M%S")
            ));
            if let Ok(json) = serde_json::to_string_pretty(session) {
                if crate::lot::write_atomic_sync(&path, json.as_bytes()).is_ok() {
                    session.session_log_path = Some(path.display().to_string());
                    path_out = Some(path);
                }
            }
        }
    }
    path_out
}

pub fn current_session() -> Option<SessionReport> {
    session_mutex().lock().ok().and_then(|g| g.clone())
}

/// Vrai si une session contient au moins un disque enregistré.
pub fn session_has_results() -> bool {
    session_mutex()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| !s.disks.is_empty()))
        .unwrap_or(false)
}

pub fn tool_versions_line() -> String {
    current_session()
        .map(|s| s.software)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(software_line)
}

pub fn set_disk_technical_log_path(disk_name: &str, path: String) {
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            if let Some(rec) = session.disks.iter_mut().find(|d| d.disk_name == disk_name) {
                rec.technical_log_path = Some(path);
            }
        }
    }
}

pub fn set_disk_verify_status(disk_name: &str, status: &str) {
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(session) = guard.as_mut() {
            if let Some(rec) = session.disks.iter_mut().find(|d| d.disk_name == disk_name) {
                rec.verify_status = status.to_string();
            }
        }
    }
}

pub fn session_ready_for_pdf() -> bool {
    session_mutex()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.disks.iter().all(|d| d.is_finished())))
        .unwrap_or(false)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::disk::DiskKind;
    use crate::helper_client::{Outcome, StepReport};
    use crate::i18n::Lang;
    use std::path::Path;

    pub(crate) fn record(name: &str, success: bool) -> DiskOperationRecord {
        DiskOperationRecord {
            disk_name: name.to_string(),
            device_path: format!("/dev/{name}"),
            media_type: "HDD".to_string(),
            model: "Test".to_string(),
            serial_number: "X".to_string(),
            firmware: "F1".to_string(),
            transport: "sata".to_string(),
            capacity: "1G".to_string(),
            size_bytes: Some(1_000_000_000),
            erase_method: "Écriture hôte".to_string(),
            tool_version: "secmet test".to_string(),
            started_at: Some("2026-01-01 10:00:00".to_string()),
            finished_at: Some("2026-01-01 11:00:00".to_string()),
            result_label: pdf_result_from_success_flag(success),
            technical_log_path: None,
            verify_status: "OK".to_string(),
            is_usb: false,
            disk_kind: "HDD".to_string(),
            root_traced: None,
            nvme_multiple_namespaces: false,
            attempt: 1,
            hidden_area_unchecked: false,
            job: Some(JobOutcomeRecord {
                disposition: if success {
                    "reusable"
                } else {
                    "destroy_required"
                }
                .into(),
                disposition_reasons: if success {
                    Vec::new()
                } else {
                    vec!["UnreadableSectors".into()]
                },
                outcome: if success { "success" } else { "failed" }.into(),
                method_code: "HOST_OVERWRITE_1_ZERO".into(),
                method_label: method_label("HOST_OVERWRITE_1_ZERO"),
                nist_level: if success { "Clear" } else { "" }.into(),
                policy: "nist-800-88r1".into(),
                seed: "ab".repeat(32),
                samples: 1003,
                anomalies: 0,
                residual_signatures: vec![],
                steps_tried: 1,
                seconds: 3600,
                detail: "validé".into(),
                whole_controller: true,
            }),
        }
    }

    pub(crate) fn session_with(disks: Vec<DiskOperationRecord>) -> SessionReport {
        SessionReport {
            certificate_id: "SEC-TEST-0001".to_string(),
            session_started_at: "2026-01-01 10:00:00".to_string(),
            session_finished_at: Some("2026-01-01 11:00:00".to_string()),
            software: "secmet test".to_string(),
            bench: BenchRecord {
                manufacturer: "Dell".into(),
                model: "OptiPlex".into(),
                serial: "S1".into(),
                ..BenchRecord::default()
            },
            session_log_path: None,
            disks,
        }
    }

    fn job_report(outcome: Outcome, level: Option<&str>) -> JobReport {
        JobReport {
            disposition: String::new(),
            disposition_reasons: Vec::new(),
            disposition_guidance: Vec::new(),
            outcome,
            achieved_level: level.map(str::to_string),
            method: Some("ATA_SANITIZE_BLOCK_ERASE".into()),
            policy: "nist-800-88r1".into(),
            seed: "cd".repeat(32),
            steps: vec![StepReport {
                index: 0,
                method: "ATA_SANITIZE_BLOCK_ERASE".into(),
                level: "Purge".into(),
                outcome,
                criterion: None,
                detail: "validé".into(),
                validation: Some(secmet_helper::runner::ValidationSummary {
                    checked: 1003,
                    anomalies: 0,
                    ..Default::default()
                }),
                signatures: vec![],
                seconds: 12,
                whole_controller: true,
            }],
            seconds: 12,
        }
    }

    #[test]
    fn relaunching_a_succeeded_disk_needs_a_new_session() {
        let session = session_with(vec![record("sda", true), record("sdb", false)]);
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Disque certifié relancé : nouvel identifiant de certificat.
        assert!(relaunches_a_success(&session, &names(&["sda"])));
        assert!(relaunches_a_success(&session, &names(&["sdc", "sda"])));
        // Relance d'un échec, ou disque nouveau : même session.
        assert!(!relaunches_a_success(&session, &names(&["sdb"])));
        assert!(!relaunches_a_success(&session, &names(&["sdc"])));
    }

    fn disk(name: &str, serial: &str, model: &str, size: u64) -> Disk {
        let mut d = Disk::from_inventory(&crate::helper_client::InventoryDisk {
            name: name.into(),
            path: format!("/dev/{name}"),
            transport: "sata".into(),
            size_bytes: size,
            model: Some(model.into()),
            ..Default::default()
        });
        d.serial = serial.into();
        d
    }

    #[test]
    fn another_disk_under_a_known_name_needs_a_new_session() {
        // Disque A (sdb, série X, 1 Go) passé dans la session, en échec.
        let mut a = record("sdb", false);
        a.started_at = Some("2026-01-01 10:00:00".into());
        let session = session_with(vec![a]);
        // Même disque relancé : même session.
        assert!(!reuses_a_name(
            &session,
            &[disk("sdb", "X", "Test", 1_000_000_000)]
        ));
        // Un autre disque a pris le nom sdb : autre série, autre modèle ou
        // autre taille.
        assert!(reuses_a_name(
            &session,
            &[disk("sdb", "Y", "Test", 1_000_000_000)]
        ));
        assert!(reuses_a_name(
            &session,
            &[disk("sdb", "X", "Autre", 1_000_000_000)]
        ));
        assert!(reuses_a_name(
            &session,
            &[disk("sdb", "X", "Test", 2_000_000_000)]
        ));
        // Nom inconnu de la session : rien à protéger.
        assert!(!reuses_a_name(&session, &[disk("sdc", "Y", "Test", 1)]));
        // Enregistré mais jamais lancé : rien n'est écrasé.
        let session = session_with(vec![record("sdb", false)]);
        let mut fresh = session.clone();
        fresh.disks[0].started_at = None;
        assert!(!reuses_a_name(&fresh, &[disk("sdb", "Y", "Test", 1)]));
    }

    #[test]
    fn each_attempt_has_its_own_certificate_number() {
        assert_eq!(disk_certificate_id("SEC-1", "sdb", 1), "SEC-1-sdb");
        assert_eq!(disk_certificate_id("SEC-1", "sdb", 0), "SEC-1-sdb");
        assert_eq!(disk_certificate_id("SEC-1", "sdb", 2), "SEC-1-sdb-2");
        // Le premier passage reste sans suffixe dans le JSON de session.
        let value = serde_json::to_value(record("sda", true)).unwrap();
        assert!(value.get("attempt").is_none());
    }

    #[test]
    fn a_relaunch_numbers_the_attempt_and_a_dropped_start_leaves_no_record() {
        let sdb = disk("sdb", "X", "Test", 1_000_000_000);
        if let Ok(mut guard) = session_mutex().lock() {
            *guard = Some(session_with(vec![]));
        }
        ensure_session_for_disks(std::slice::from_ref(&sdb));
        mark_disk_started("sdb", &sdb);
        finish_disk_failed("sdb", "échec");
        let first = current_session().unwrap();
        assert_eq!(first.disks[0].attempt, 1);
        // « Relancer les échoués » : même session, deuxième passage.
        ensure_session_for_disks(std::slice::from_ref(&sdb));
        mark_disk_started("sdb", &sdb);
        let second = current_session().unwrap();
        assert_eq!(second.certificate_id, first.certificate_id);
        assert_eq!(second.disks[0].attempt, 2);
        // Disque échangé détecté au lancement : l'enregistrement est retiré.
        forget_disk_start("sdb");
        assert!(current_session().unwrap().disks.is_empty());
        clear_session();
    }

    #[test]
    fn progress_survives_a_crash_and_keeps_only_finished_disks() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("sessions");
        // Lancement de trois disques, coupé pendant le troisième.
        let mut running = record("sdc", true);
        running.finished_at = None;
        let mut session = session_with(vec![record("sda", true), record("sdb", false), running]);
        session.session_finished_at = None;
        save_progress_in(&dir, &session).unwrap();
        // Fichier privé, sans reste de fichier temporaire.
        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["session_progress_SEC-TEST-0001.json"]);

        let back = interrupted_session_in(&dir, "SEC-TEST-0001").unwrap();
        let disks: Vec<&str> = back.disks.iter().map(|d| d.disk_name.as_str()).collect();
        assert_eq!(disks, ["sda", "sdb"]);
        assert!(back.disks[0].is_success() && !back.disks[1].is_success());
        // Une autre session ne lit pas celle-ci.
        assert!(interrupted_session_in(&dir, "SEC-AUTRE").is_none());

        // Reprise hors lot : même contenu, session close, fichier réécrit
        // sans le disque inachevé.
        let restored = take_interrupted_session_from(&dir).unwrap();
        assert_eq!(restored.disks.len(), 2);
        assert!(restored.session_finished_at.is_some());
        let text = fs::read_to_string(progress_path_in(&dir, "SEC-TEST-0001")).unwrap();
        assert!(!text.contains("sdc"));

        // Abandon : plus rien à reprendre.
        discard_progress_in(&dir, "SEC-TEST-0001");
        assert!(take_interrupted_session_from(&dir).is_none());
        assert!(interrupted_session_in(&dir, "SEC-TEST-0001").is_none());
    }

    #[test]
    fn a_progress_without_finished_disk_or_unreadable_is_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut running = record("sda", true);
        running.finished_at = None;
        save_progress_in(dir, &session_with(vec![running])).unwrap();
        fs::write(dir.join("session_progress_SEC-CASSE.json"), b"{ tronqu").unwrap();
        // Fichier renommé à la main : son contenu ne nomme pas cette session.
        let mut other = session_with(vec![record("sdb", true)]);
        other.certificate_id = "SEC-AILLEURS".into();
        fs::write(
            dir.join("session_progress_SEC-FAUX.json"),
            serde_json::to_vec(&other).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("journal.log"), b"x").unwrap();
        assert!(take_interrupted_session_from(dir).is_none());
        // Les progressions inutilisables sont retirées, rien d'autre.
        let mut left: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["journal.log"]);
        // Dossier absent : rien à reprendre, pas d'erreur.
        assert!(take_interrupted_session_from(&dir.join("absent")).is_none());
    }

    #[test]
    fn an_unchecked_hidden_area_is_a_reserve_on_the_certificate() {
        let mut rec = record("sda", true);
        let session = session_with(vec![rec.clone()]);
        let reserve = "zones cachées du disque (HPA/DCO/AMA) non contrôlées";
        let a = super::pdf::attestation_from_record(&session, &rec, "Op", "2026-01-01", Lang::Fr);
        assert!(!a.erasure.caveats.iter().any(|c| c.contains(reserve)));
        rec.hidden_area_unchecked = true;
        let a = super::pdf::attestation_from_record(&session, &rec, "Op", "2026-01-01", Lang::Fr);
        assert!(
            a.erasure.caveats.iter().any(|c| c.contains(reserve)),
            "{:?}",
            a.erasure.caveats
        );
    }

    #[test]
    fn job_outcome_record_reads_the_report() {
        let rec = job_outcome_record(&job_report(Outcome::Success, Some("Purge")));
        assert_eq!(rec.outcome, "success");
        assert_eq!(rec.nist_level, "Purge");
        assert_eq!(rec.method_code, "ATA_SANITIZE_BLOCK_ERASE");
        assert_eq!(rec.method_label, "ATA Sanitize Block Erase");
        assert_eq!(rec.samples, 1003);
        assert_eq!(rec.seed.len(), 64);
        let failed = job_outcome_record(&job_report(Outcome::Failed, None));
        assert_eq!(failed.outcome, "failed");
        assert!(failed.nist_level.is_empty());
    }

    #[test]
    fn old_session_reports_without_the_new_fields_still_load() {
        let mut value = serde_json::to_value(record("sda", true)).unwrap();
        let obj = value.as_object_mut().unwrap();
        obj.remove("job");
        obj.remove("firmware");
        obj.remove("size_bytes");
        let back: DiskOperationRecord = serde_json::from_value(value).unwrap();
        assert!(back.job.is_none());
        assert!(back.firmware.is_empty());
        let session = serde_json::to_value(session_with(vec![])).unwrap();
        let mut session = session;
        session.as_object_mut().unwrap().remove("bench");
        session.as_object_mut().unwrap().remove("software");
        let back: SessionReport = serde_json::from_value(session).unwrap();
        assert_eq!(back.bench, BenchRecord::default());
    }

    #[test]
    fn media_labels_and_result_labels() {
        assert_eq!(media_label(DiskKind::HddUsb, true), "HDD-USB");
        assert_eq!(media_label(DiskKind::SsdNvme, true), "NVME-USB");
        assert_eq!(media_label(DiskKind::SsdUsb, true), "SSD-USB");
        assert_eq!(media_label(DiskKind::Hdd, false), "HDD");
        assert_eq!(media_label(DiskKind::SsdSata, false), "SSD SATA");
        assert_eq!(pdf_result_label(false), "Échec");
        assert_eq!(pdf_result_from_success_flag(true), "Succès");
        assert_eq!(
            method_label("HOST_OVERWRITE_3_ZERO"),
            "Écriture hôte : 3 passes pseudo-aléatoires + zéros"
        );
        assert_eq!(
            method_label("NVME_SANITIZE_OVERWRITE_2"),
            "NVMe Sanitize Overwrite (2 passes)"
        );
        assert_eq!(method_label("INCONNU"), "INCONNU");
    }

    #[test]
    fn method_labels_follow_the_requested_language() {
        assert_eq!(
            labels::method_label_in(Lang::En, "HOST_OVERWRITE_1_ZERO"),
            "Host overwrite: 1 pseudo-random pass + zeros"
        );
        assert_eq!(
            labels::method_label_in(Lang::De, "HOST_OVERWRITE_3"),
            "Host-Überschreibung: 3 Pseudozufallsdurchgänge"
        );
        assert_eq!(
            labels::method_label_in(Lang::De, "ATA_SANITIZE_BLOCK_ERASE"),
            "ATA Sanitize Block Erase"
        );
        assert_eq!(
            method_label("HOST_OVERWRITE_1_ZERO"),
            "Écriture hôte : 1 passe pseudo-aléatoire + zéros"
        );
    }

    #[test]
    fn attestation_free_text_is_written_in_the_pdf_language() {
        let session = session_with(vec![record("sda", true)]);
        let mut usb = record("sda", true);
        usb.is_usb = true;
        usb.serial_number = String::new();
        usb.verify_status = "non effectuée".into();
        let fr =
            pdf::attestation_from_record(&session, &usb, "Op", "2026-01-01 11:05:00", Lang::Fr);
        let en =
            pdf::attestation_from_record(&session, &usb, "Op", "2026-01-01 11:05:00", Lang::En);
        assert_eq!(fr.erasure.caveats.len(), en.erasure.caveats.len());
        assert!(fr.erasure.caveats[0].starts_with("disque derrière un pont USB"));
        assert!(en.erasure.caveats[0].starts_with("disk behind a USB bridge"));
        assert_eq!(en.disk.serial, "Not available");
        assert_eq!(en.validation.verify_status, "not performed");
        assert_eq!(
            en.erasure.method_label,
            "Host overwrite: 1 pseudo-random pass + zeros"
        );
        // Seuls les textes changent : les faits attestés sont identiques.
        assert_eq!(fr.erasure.method_code, en.erasure.method_code);
        assert_eq!(fr.validation.evidence_sha256, en.validation.evidence_sha256);
        en.validate().unwrap();
    }

    #[test]
    fn open_pdf_missing_file_returns_error() {
        let err = open_pdf(Path::new("/tmp/secmet-nonexistent-cert.pdf")).unwrap_err();
        assert!(err.contains("introuvable") || err.contains("Impossible"));
    }

    #[test]
    fn pdf_filename_grouped_uses_lot_suffix() {
        assert_eq!(
            pdf_filename_grouped("SEC-20260101-ABCD"),
            "SEC-20260101-ABCD-lot.pdf"
        );
    }

    #[test]
    fn attestation_is_built_from_the_job_record() {
        let session = session_with(vec![record("sda", true)]);
        let a = pdf::attestation_from_record(
            &session,
            &session.disks[0],
            "Op Test",
            "2026-01-01 11:05:00",
            Lang::Fr,
        );
        assert_eq!(a.certificate_id, "SEC-TEST-0001-sda");
        assert_eq!(a.erasure.method_code, "HOST_OVERWRITE_1_ZERO");
        assert_eq!(a.erasure.nist_level, secmet_attest::model::NistLevel::Clear);
        assert_eq!(a.erasure.duration_seconds, Some(3600));
        assert_eq!(a.validation.kind, "canaries");
        assert_eq!(a.validation.samples, 1003);
        assert_eq!(a.validation.seed.as_deref(), Some("ab".repeat(32).as_str()));
        assert_eq!(a.bench.manufacturer, "Dell");
        assert_eq!(a.disk.size_bytes, Some(1_000_000_000));
        a.validate().unwrap();

        let mut purge = record("sdb", true);
        if let Some(job) = purge.job.as_mut() {
            job.nist_level = "Purge".into();
            job.method_code = "ATA_SANITIZE_BLOCK_ERASE".into();
        }
        let a =
            pdf::attestation_from_record(&session, &purge, "Op", "2026-01-01 11:05:00", Lang::Fr);
        assert_eq!(a.erasure.nist_level, secmet_attest::model::NistLevel::Purge);
        a.validate().unwrap();

        let failed = record("sdc", false);
        let a =
            pdf::attestation_from_record(&session, &failed, "Op", "2026-01-01 11:05:00", Lang::Fr);
        assert_eq!(a.erasure.outcome, secmet_attest::model::Outcome::Failed);
        // Le sort du support et ses raisons sont signés avec l'attestation.
        assert_eq!(
            a.erasure.disposition,
            Some(secmet_attest::model::Disposition::DestroyRequired)
        );
        assert_eq!(a.erasure.disposition_reasons, ["UnreadableSectors"]);
        let ok = record("sdb", true);
        let a_ok =
            pdf::attestation_from_record(&session, &ok, "Op", "2026-01-01 11:05:00", Lang::Fr);
        assert_eq!(
            a_ok.erasure.disposition,
            Some(secmet_attest::model::Disposition::Reusable)
        );
        assert_eq!(
            a.erasure.nist_level,
            secmet_attest::model::NistLevel::NotClassified
        );
        a.validate().unwrap();

        let mut no_job = record("sdd", true);
        no_job.job = None;
        let a =
            pdf::attestation_from_record(&session, &no_job, "Op", "2026-01-01 11:05:00", Lang::Fr);
        assert_eq!(
            a.erasure.nist_level,
            secmet_attest::model::NistLevel::NotClassified
        );
        assert_eq!(a.validation.kind, "none");
    }
}
