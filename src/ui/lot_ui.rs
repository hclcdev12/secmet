//! Lots persistants côté interface (Annexe M) : dialogue au démarrage
//! (continuer, clôturer, ouvrir), bandeau dans la fenêtre, contrôle de
//! doublon avant un effacement, enregistrement de la machine au lancement,
//! certificats automatiques en fin d'effacement, clôture (PDF groupé,
//! manifeste signé, copie sur la partition d'export, archivage).
//!
//! Actif seulement avec un dossier de données dédié (clé USB,
//! `SECMET_DATA_DIR`) : sur un banc installé, la session reste le lot.
//! Le lot actif vit dans un `thread_local` du fil GTK ; son dossier est
//! publié dans [`crate::lot`] pour que journaux et certificats y aillent.

use gtk4::prelude::*;
use gtk4::{ApplicationWindow, Box as GtkBox, Button, Dialog, Entry, Label, Orientation};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use secmet_attest::sign::SignedAttestation;
use secmet_attest::{export, manifest, sha256_hex};

use crate::certificate::{self, CertificatePdfMode};
use crate::disk::Disk;
use crate::i18n::{self, count_text, plural_key, tr, trf};
use crate::lot::{self, CertificateRef, DiskIdentity, EntryStatus, Lot, LotScope, MachineIdentity};
use crate::{helper_client, paths, pdf_logo, settings};

use super::app_theme::apply_color_scheme_class;
use super::dialogs::show_error_dialog;

thread_local! {
    static ACTIVE: RefCell<Option<Lot>> = const { RefCell::new(None) };
    static CURRENT_ENTRY: Cell<Option<u32>> = const { Cell::new(None) };
    static PENDING_REPLACE: Cell<Option<u32>> = const { Cell::new(None) };
    static BANNER: RefCell<Option<glib::WeakRef<GtkBox>>> = const { RefCell::new(None) };
    /// Lot qui ne doit plus recevoir d'effacement, avec le message pour
    /// l'opérateur : il ne peut plus être écrit (journal ou `lot.json`
    /// refusés, reprise impossible ; audit de logique du 2026-12-08, M1), ou
    /// il a été ouvert sous une autre version de SecMet (M10). Plutôt que
    /// des effacements hors du lot, ou sous une autre version, sans le dire.
    static BLOCKED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Lot devenu inutilisable : effacements bloqués, bandeau d'alerte.
fn fail(error: &str) {
    eprintln!("Lot : {error}");
    block(trf(
        "Lot inutilisable ({error}). Aucun effacement ne sera lancé : il ne serait \
         pas enregistré au lot. Libérez de la place sur la partition de données si elle \
         est pleine, puis relancez SecMet.",
        &[("error", error)],
    ));
}

/// Effacements bloqués avec ce message (bandeau, refus au lancement).
fn block(text: String) {
    BLOCKED.with(|b| *b.borrow_mut() = Some(text));
    refresh_banner();
}

/// Message de blocage des effacements, s'il y en a un.
fn broken_text() -> Option<String> {
    BLOCKED.with(|b| b.borrow().clone())
}

/// Avant tout lancement (et avant de toucher à la session de
/// certificats) : message si le lot interdit d'effacer.
pub(super) fn start_blocked() -> Option<String> {
    if enabled() {
        broken_text()
    } else {
        None
    }
}

/// Oublie un « Remplacer » choisi pour un lancement qui n'a pas eu lieu.
pub(super) fn forget_pending_replace() {
    PENDING_REPLACE.set(None);
}

/// Lots : toujours sur la clé (dossier de données dédié), sinon sur
/// demande (Réglages, « Mode lot »).
pub(super) fn enabled() -> bool {
    paths::dedicated_data_dir() || settings::load().lots_enabled
}

/// Portée des lots de ce poste : machines sur la clé live, disques sur un
/// poste installé (la machine est toujours le banc).
pub(super) fn scope_here() -> LotScope {
    if paths::dedicated_data_dir() {
        LotScope::Machines
    } else {
        LotScope::Disks
    }
}

/// « 7 machines » ou « 16 disques » selon la portée du lot.
fn units_text(lot: &Lot) -> String {
    let count = lot.units_count() as usize;
    match lot.state().scope {
        LotScope::Machines => count_text(count, "{count} machine", "{count} machines"),
        LotScope::Disks => count_text(count, "{count} disque", "{count} disques"),
    }
}

/// Dossier à ouvrir pour « voir les certificats » : le lot en cours, sinon
/// sur la clé les lots clôturés (`archive/`), sur un poste le dossier de
/// sortie (certificats et lots clôturés).
pub(super) fn certificates_folder() -> PathBuf {
    if let Some(dir) = with_active(|lot| lot.certificates_dir()) {
        return dir;
    }
    if !crate::output::applies() {
        let archive = paths::archive_dir();
        if archive.is_dir() {
            return archive;
        }
        return certificate::certificates_dir();
    }
    // Poste : le dossier de sortie, où arrivent aussi les lots clôturés.
    crate::output::display_dir()
}

/// Nombre de certificats déjà enregistrés au lot pour cette session
/// (machine conclue) ; `None` si la session n'y est pas enregistrée.
pub(super) fn session_registered(session_id: &str) -> Option<usize> {
    with_active(|lot| {
        lot.state()
            .entries
            .iter()
            .filter(|e| e.session_id == session_id && e.status != EntryStatus::Replaced)
            .filter(|e| matches!(e.status, EntryStatus::Finished | EntryStatus::Failed))
            .map(|e| e.certificates.len())
            .find(|n| *n > 0)
    })
    .flatten()
}

/// « Générer le PDF » alors que les certificats de la machine sont déjà
/// au lot : les régénérer écraserait les fichiers enregistrés (empreinte
/// différente à la clôture). On propose d'ouvrir le dossier.
pub(super) fn show_already_registered_dialog(window: &ApplicationWindow, count: usize) {
    let (dialog, content, buttons) = dialog_frame(window, &tr("Certificats déjà produits"));
    content.append(&note(&trf(
        "Les certificats de cette machine ont déjà été produits et enregistrés au lot \
         ({files}). Les régénérer les rendrait différents de ceux du journal du lot.",
        &[(
            "files",
            &count_text(count, "{count} fichier", "{count} fichiers"),
        )],
    )));
    let open = Button::with_label(&tr("Ouvrir le dossier"));
    let close = Button::with_label(&tr("Fermer"));
    close.add_css_class("suggested-action");
    buttons.append(&open);
    buttons.append(&close);
    content.append(&buttons);
    {
        let window = window.clone();
        open.connect_clicked(move |_| {
            if let Err(e) = certificate::open_folder(&certificates_folder()) {
                show_error_dialog(&window, &tr("Lot"), &e);
            }
        });
    }
    {
        let dialog = dialog.clone();
        close.connect_clicked(move |_| dialog.close());
    }
    dialog.present();
}

/// Certificat dont le fichier ne correspond plus à l'empreinte du journal.
struct StaleCertificate {
    entry: u32,
    certificate_id: String,
    file: String,
    sha256: String,
}

/// Contrôle d'intégrité avant clôture. Un fichier régénéré (bouton
/// « Générer le PDF » après l'enregistrement) est accepté s'il est signé
/// par la clé de ce poste et désigne la même session ; sinon erreur.
fn stale_certificates(lot: &Lot) -> Result<Vec<StaleCertificate>, String> {
    let dir = lot.certificates_dir();
    // Clé publique seule (`.pub`) : le contrôle n'a pas besoin de la clé
    // privée et ne la crée jamais.
    let trusted = vec![certificate::signing_public_key_hex()?];
    let mut stale = Vec::new();
    for entry in lot
        .state()
        .entries
        .iter()
        .filter(|e| e.status != EntryStatus::Replaced)
    {
        for r in &entry.certificates {
            let path = dir.join(&r.file);
            let text =
                fs::read_to_string(&path).map_err(|e| format!("{} : {e}", path.display()))?;
            let envelope: SignedAttestation =
                serde_json::from_str(&text).map_err(|e| format!("{} : {e}", path.display()))?;
            let digest = manifest::envelope_sha256(&envelope).map_err(|e| e.to_string())?;
            if digest == r.sha256 {
                continue;
            }
            let same_origin = envelope.payload.certificate_id == r.certificate_id
                && envelope.payload.session_id == entry.session_id
                && same_disk_as_entry(&envelope.payload.disk, &entry.disks)
                && secmet_attest::sign::verify(&envelope, &trusted)
                    .map(|v| v.trusted)
                    .unwrap_or(false);
            if !same_origin {
                return Err(trf(
                    "{file} : signé par une autre clé ou pour une autre machine, clôture impossible",
                    &[("file", &r.file)],
                ));
            }
            stale.push(StaleCertificate {
                entry: entry.id,
                certificate_id: r.certificate_id.clone(),
                file: r.file.clone(),
                sha256: digest,
            });
        }
    }
    Ok(stale)
}

/// Le certificat régénéré décrit-il un disque de l'entrée ? Même nœud et,
/// si l'entrée en a relevé un, même numéro de série : un autre disque passé
/// sous le même nom ne remplace jamais le certificat du premier.
fn same_disk_as_entry(
    disk: &secmet_attest::model::DiskFacts,
    entry_disks: &[lot::DiskIdentity],
) -> bool {
    entry_disks
        .iter()
        .any(|d| d.name == disk.name && (d.serial.trim().is_empty() || d.serial == disk.serial))
}

/// Un lot est ouvert dans cette session.
pub(super) fn is_active() -> bool {
    ACTIVE.with(|a| a.borrow().is_some())
}

/// Identifiant du lot actif (ouvert), s'il y en a un.
pub(super) fn active_id() -> Option<String> {
    ACTIVE.with(|a| a.borrow().as_ref().map(|lot| lot.id().to_string()))
}

/// Lot ouvert, à l'écran ou seulement sur le disque (mode lot décoché
/// depuis son ouverture) : une mise à jour ne doit pas s'installer tant
/// qu'il n'est pas clôturé (D14 ; audit de logique du 2026-12-08, M9).
pub(super) fn open_lot_id() -> Option<String> {
    active_id().or_else(|| {
        Lot::find_open(&paths::lots_dir())
            .ok()
            .flatten()
            .map(|lot| lot.id().to_string())
    })
}

fn set_active(lot: Option<Lot>) {
    // Un « Remplacer » vise une entrée du lot précédent.
    PENDING_REPLACE.set(None);
    // Plus de lot (clôturé, abandonné) : plus rien à bloquer.
    if lot.is_none() {
        BLOCKED.with(|b| *b.borrow_mut() = None);
    }
    lot::set_active_dir(lot.as_ref().map(|l| l.dir().to_path_buf()));
    ACTIVE.with(|a| *a.borrow_mut() = lot);
    refresh_banner();
}

fn with_active<R>(f: impl FnOnce(&mut Lot) -> R) -> Option<R> {
    ACTIVE.with(|a| a.borrow_mut().as_mut().map(f))
}

fn machine_identity() -> MachineIdentity {
    helper_client::current()
        .and_then(|h| helper_client::host_info(&h).ok())
        .map(|h| MachineIdentity {
            manufacturer: h.manufacturer,
            model: h.model,
            serial: h.serial,
            hostname: h.hostname,
        })
        .unwrap_or_default()
}

fn disk_identities(disks: &[Disk]) -> Vec<DiskIdentity> {
    disks
        .iter()
        .map(|d| DiskIdentity {
            name: d.name.clone(),
            model: d.model.clone(),
            serial: d.serial.clone(),
            size_bytes: (d.size_bytes > 0).then_some(d.size_bytes),
        })
        .collect()
}

fn status_label(status: EntryStatus) -> String {
    tr(match status {
        EntryStatus::InProgress => "statut : en cours",
        EntryStatus::Finished => "statut : terminée",
        EntryStatus::Failed => "statut : en échec",
        EntryStatus::Interrupted => "statut : interrompue",
        EntryStatus::Replaced => "statut : remplacée",
    })
}

// ── Bandeau ─────────────────────────────────────────────────────────────────

/// Bandeau « Lot … » avec le bouton Clôturer ; invisible sans lot actif.
pub(super) fn banner(window: &ApplicationWindow) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 12);
    row.add_css_class("lot-banner");
    row.set_visible(false);
    let label = Label::new(None);
    label.set_wrap(true);
    label.set_xalign(0.0);
    label.set_hexpand(true);
    row.append(&label);
    let close_btn = Button::with_label(&tr("Clôturer"));
    close_btn.set_valign(gtk4::Align::Center);
    row.append(&close_btn);
    {
        let window = window.clone();
        close_btn.connect_clicked(move |_| close_dialog(&window, None));
    }
    BANNER.with(|slot| *slot.borrow_mut() = Some(row.downgrade()));
    refresh_banner();
    row
}

fn banner_text() -> Option<String> {
    if let Some(text) = broken_text() {
        return Some(text);
    }
    with_active(|lot| {
        let s = lot.state();
        let mut text = trf(
            "Lot {id} · {operator} · {units}",
            &[
                ("id", &s.id),
                ("operator", &s.operator),
                ("units", &units_text(lot)),
            ],
        );
        if !s.reference.is_empty() {
            text.push_str(" · ");
            text.push_str(&trf(
                "Référence : {reference}",
                &[("reference", &s.reference)],
            ));
        }
        text
    })
}

pub(super) fn refresh_banner() {
    let text = banner_text();
    BANNER.with(|slot| {
        let Some(row) = slot.borrow().as_ref().and_then(|w| w.upgrade()) else {
            return;
        };
        if let Some(label) = row.first_child().and_downcast::<Label>() {
            label.set_text(text.as_deref().unwrap_or_default());
        }
        row.set_visible(text.is_some());
    });
}

// ── Dialogues ───────────────────────────────────────────────────────────────

fn dialog_frame(window: &ApplicationWindow, title: &str) -> (Dialog, GtkBox, GtkBox) {
    let dialog = Dialog::builder()
        .title(title)
        .modal(true)
        .transient_for(window)
        .build();
    apply_color_scheme_class(&dialog);
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(14);
    content.set_margin_bottom(14);
    content.set_margin_start(18);
    content.set_margin_end(18);
    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(gtk4::Align::End);
    buttons.set_margin_top(6);
    dialog.set_child(Some(&content));
    dialog.set_default_size(560, -1);
    (dialog, content, buttons)
}

/// Dialogue d'attente (roue + texte), sans bouton : fermé par l'appelant.
fn busy_dialog(window: &ApplicationWindow, title: &str, text: &str) -> Dialog {
    let (dialog, content, _buttons) = dialog_frame(window, title);
    dialog.set_deletable(false);
    let row = GtkBox::new(Orientation::Horizontal, 12);
    let spinner = gtk4::Spinner::new();
    spinner.set_size_request(28, 28);
    spinner.start();
    row.append(&spinner);
    let label = note(text);
    label.set_valign(gtk4::Align::Center);
    row.append(&label);
    content.append(&row);
    dialog.set_default_size(480, -1);
    dialog.present();
    dialog
}

fn note(text: &str) -> Label {
    let l = Label::new(Some(text));
    l.set_wrap(true);
    l.set_xalign(0.0);
    l
}

type Done = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

fn once(done: &Done) {
    if let Some(f) = done.borrow_mut().take() {
        f();
    }
}

/// Au démarrage : reprend le lot ouvert ou propose d'en ouvrir un, puis
/// `on_done` (chargement de l'inventaire). Sans dossier dédié : `on_done`
/// tout de suite.
pub(super) fn startup(window: &ApplicationWindow, on_done: Box<dyn FnOnce()>) {
    // Une mise à jour vient d'être installée : pas de lot sous l'ancien
    // binaire, il s'ouvrira à la relance.
    if !enabled() || crate::busy::restart_pending() {
        on_done();
        return;
    }
    // Horloge d'abord (§M.7) : les horodatages du lot en dépendent.
    let window_lot = window.clone();
    super::clock_ui::startup(window, Box::new(move || startup_lot(&window_lot, on_done)));
}

fn startup_lot(window: &ApplicationWindow, on_done: Box<dyn FnOnce()>) {
    // Lot dont lot.json ne se charge plus : même issue qu'un lot qu'on ne
    // peut pas reprendre (mis de côté, ou effacements bloqués).
    if let Some((dir, error)) = Lot::unreadable_open(&paths::lots_dir()).into_iter().next() {
        let id = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        show_unrecoverable_dialog(window, dir, &id, &error, on_done);
        return;
    }
    match Lot::find_open(&paths::lots_dir()) {
        Err(e) => {
            show_error_dialog(window, &tr("Lot"), &e);
            on_done();
        }
        Ok(Some(mut lot)) => {
            let id = lot.id().to_string();
            let mut notices = Vec::new();
            match lot.recover() {
                Err(e) => {
                    show_unrecoverable_dialog(window, lot.dir().to_path_buf(), &id, &e, on_done);
                    return;
                }
                Ok(report) => {
                    if report.discarded_bytes > 0 {
                        notices.push(tr(
                            "Dernière ligne du journal du lot incomplète (coupure pendant \
                             son écriture) : retirée, et le retrait est consigné au journal.",
                        ));
                    }
                    if report.replayed > 0 {
                        notices.push(tr(
                            "État du lot rattrapé sur son journal (une écriture avait été \
                             refusée).",
                        ));
                    }
                }
            }
            // Clôture ou abandon journalisés juste avant une coupure : le lot
            // est archivé, il n'y a plus de lot en cours.
            if lot.state().status != lot::LotStatus::Open {
                let closed = lot.state().status == lot::LotStatus::Closed;
                let message = match lot.archive(&paths::archive_dir()) {
                    Ok(archived) => {
                        let mut text = trf(
                            "Le lot {id} avait été clôturé ou abandonné juste avant l'arrêt \
                             de SecMet : il est archivé ({path}).",
                            &[("id", &id), ("path", &archived.display().to_string())],
                        );
                        // Clôture journalisée, livrables peut-être pas encore
                        // copiés : copie refaite, comme à la clôture.
                        if closed {
                            text.push_str("\n\n");
                            text.push_str(&match export_closed(&archived, &id) {
                                Ok(Some(target)) => trf(
                                    "Livrables copiés : {path}",
                                    &[("path", &target.display().to_string())],
                                ),
                                Ok(None) => String::new(),
                                Err(e) => trf(
                                    "Copie des livrables impossible : {error}",
                                    &[("error", &e)],
                                ),
                            });
                        }
                        text.trim_end().to_string()
                    }
                    Err(e) => trf(
                        "Le lot {id} avait été clôturé ou abandonné juste avant l'arrêt de \
                         SecMet, mais son archivage a échoué : {error}",
                        &[("id", &id), ("error", &e)],
                    ),
                };
                show_error_dialog(window, &tr("Lot"), &message);
                show_open_dialog(window, on_done);
                return;
            }
            // Lot ouvert sous une autre version (système de la clé réécrit,
            // AppImage remplacée, paquet installé à la main) : seule sa
            // clôture est possible (D14 ; audit de logique, M10).
            let running = certificate::software_line();
            if lot.state().software != running {
                let text = trf(
                    "Lot {id} ouvert sous {lot_software}, ce SecMet est {software} : un lot \
                     n'est traité que par une seule version. Clôturez-le ; aucun effacement ne \
                     sera lancé dans ce lot.",
                    &[
                        ("id", &id),
                        ("lot_software", &lot.state().software),
                        ("software", &running),
                    ],
                );
                block(text.clone());
                notices.push(text);
            }
            // Entrées restées « en cours » dont la session a laissé des
            // disques terminés sur le disque : certifiés et rattachés avant
            // que le reste ne passe « interrompu ».
            let recovered =
                recover_interrupted_entries(&mut lot, |dir, session, disks, operator| {
                    certificate::render_pdf_bundle_in(
                        dir,
                        session,
                        disks,
                        operator,
                        CertificatePdfMode::PerDisk,
                    )
                    .map(|exported| certificate_refs(&exported.signed, disks))
                });
            if recovered.certificates > 0 {
                notices.push(trf(
                    "Effacement interrompu (plantage ou coupure) : les disques déjà terminés \
                     ont été retrouvés et enregistrés au lot ({certificates}). Les disques \
                     qui n'avaient pas fini sont à relancer.",
                    &[(
                        "certificates",
                        &count_text(
                            recovered.certificates,
                            "{count} certificat",
                            "{count} certificats",
                        ),
                    )],
                ));
            }
            for error in &recovered.errors {
                notices.push(trf(
                    "Résultats d'un effacement interrompu retrouvés mais non enregistrés au \
                     lot : {error}",
                    &[("error", error)],
                ));
            }
            let interrupted = match lot.mark_interrupted() {
                Ok(ids) => ids.len(),
                Err(e) => {
                    fail(&e);
                    notices.push(broken_text().unwrap_or(e));
                    0
                }
            };
            show_resume_dialog(window, lot, interrupted, notices, on_done);
        }
        Ok(None) => show_open_dialog(window, on_done),
    }
}

/// Références de lot des certificats signés des disques `disks`.
fn certificate_refs(
    signed: &[secmet_attest::sign::SignedAttestation],
    disks: &[String],
) -> Vec<CertificateRef> {
    signed
        .iter()
        .filter(|s| disks.contains(&s.payload.disk.name))
        .filter_map(|s| {
            Some(CertificateRef {
                certificate_id: s.payload.certificate_id.clone(),
                file: format!("{}.json", export::safe_filename(&s.payload.certificate_id)),
                sha256: manifest::envelope_sha256(s).ok()?,
            })
        })
        .collect()
}

/// Bilan de [`recover_interrupted_entries`].
#[derive(Debug, Default, PartialEq, Eq)]
struct RecoveredEntries {
    /// Certificats rattachés au lot.
    certificates: usize,
    /// Entrées retrouvées mais non conclues (texte pour l'opérateur).
    errors: Vec<String>,
}

/// Au démarrage, avant `mark_interrupted` : chaque entrée restée « en
/// cours » (SecMet planté ou poste coupé pendant un lancement) dont la
/// session a laissé sa progression dans `sessions/` est conclue avec les
/// certificats de ses disques déjà terminés (audit technique du
/// 2026-12-15, point 2). `render` produit les certificats des disques
/// nommés dans le dossier du lot et rend leurs références.
///
/// L'entrée est « terminée » si tous ses disques ont fini en succès,
/// « en échec » sinon (un disque inachevé reste à relancer). Sans disque
/// terminé, ou si la génération échoue, l'entrée est laissée « en cours » :
/// `mark_interrupted` la passe « interrompue », comme avant.
fn recover_interrupted_entries(
    lot: &mut Lot,
    render: impl Fn(
        &std::path::Path,
        &certificate::SessionReport,
        &[String],
        &str,
    ) -> Result<Vec<CertificateRef>, String>,
) -> RecoveredEntries {
    let mut out = RecoveredEntries::default();
    let pending: Vec<(u32, String, Vec<DiskIdentity>)> = lot
        .state()
        .entries
        .iter()
        .filter(|e| e.status == EntryStatus::InProgress)
        .map(|e| (e.id, e.session_id.clone(), e.disks.clone()))
        .collect();
    let sessions = lot.sessions_dir();
    let certificates = lot.certificates_dir();
    let operator = lot.state().operator.clone();
    for (entry, session_id, disks) in pending {
        let Some(mut session) = certificate::interrupted_session_in(&sessions, &session_id) else {
            continue;
        };
        // Les seuls disques de cette entrée : une relance dans la même
        // session ne rattache pas une seconde fois ceux du lancement
        // précédent, déjà au lot.
        session.disks.retain(|rec| {
            disks.iter().any(|d| {
                d.name == rec.disk_name && (d.serial.is_empty() || d.serial == rec.serial_number)
            })
        });
        if session.disks.is_empty() {
            continue;
        }
        let names: Vec<String> = session.disks.iter().map(|d| d.disk_name.clone()).collect();
        let complete = names.len() == disks.len() && session.disks.iter().all(|d| d.is_success());
        let status = if complete {
            EntryStatus::Finished
        } else {
            EntryStatus::Failed
        };
        let refs = match render(&certificates, &session, &names, &operator) {
            Ok(refs) if !refs.is_empty() => refs,
            Ok(_) => {
                out.errors
                    .push(format!("session {session_id} : aucun certificat produit"));
                continue;
            }
            Err(e) => {
                out.errors.push(format!("session {session_id} : {e}"));
                continue;
            }
        };
        let count = refs.len();
        match lot.finish_machine(entry, status, refs) {
            Ok(()) => {
                out.certificates += count;
                certificate::discard_progress_in(&sessions, &session_id);
            }
            Err(e) => out.errors.push(format!("session {session_id} : {e}")),
        }
    }
    out
}

/// Lot ouvert qui ne peut pas être repris (journal rompu ou modifié,
/// `lot.json` en avance) : aucun effacement ne peut y être enregistré.
/// « Mettre de côté » le range intact dans l'archive et propose un nouveau
/// lot ; « Plus tard » laisse les effacements bloqués (audit de logique du
/// 2026-12-08, M1 : sans cette issue, l'opérateur restait bloqué).
fn show_unrecoverable_dialog(
    window: &ApplicationWindow,
    dir: PathBuf,
    id: &str,
    error: &str,
    on_done: Box<dyn FnOnce()>,
) {
    let (dialog, content, buttons) = dialog_frame(window, &tr("Lot illisible"));
    content.append(&note(&trf(
        "Le lot {id} ne peut pas être repris : {error}. Son journal ou son état \
         (lot.json) est abîmé ou a été modifié ; aucun effacement ne peut plus y être enregistré.\n\n« Mettre de côté » le \
         range intact dans l'archive, pour examen, et permet d'ouvrir un nouveau lot.",
        &[("id", id), ("error", error)],
    )));
    let later = Button::with_label(&tr("Plus tard"));
    let aside = Button::with_label(&tr("Mettre de côté"));
    aside.add_css_class("suggested-action");
    buttons.append(&later);
    buttons.append(&aside);
    content.append(&buttons);
    let done: Done = Rc::new(RefCell::new(Some(on_done)));
    let blocked = trf(
        "Lot {id} illisible ({error}) : aucun effacement ne sera lancé. Relancez SecMet \
         pour le mettre de côté.",
        &[("id", id), ("error", error)],
    );
    {
        let dialog = dialog.clone();
        let window = window.clone();
        let done = done.clone();
        let id = id.to_string();
        let blocked = blocked.clone();
        aside.connect_clicked(move |_| {
            // Pris avant la fermeture : close_request n'a plus rien à faire.
            let Some(f) = done.borrow_mut().take() else {
                return;
            };
            dialog.close();
            match Lot::set_aside(&dir, &paths::archive_dir()) {
                Ok(path) => {
                    show_error_dialog(
                        &window,
                        &tr("Lot"),
                        &trf(
                            "Lot {id} mis de côté : {path}",
                            &[("id", &id), ("path", &path.display().to_string())],
                        ),
                    );
                    // Autre lot illisible, lot ouvert valable, ou nouveau
                    // lot : la reprise recommence.
                    startup_lot(&window, f);
                }
                Err(e) => {
                    block(blocked.clone());
                    show_error_dialog(&window, &tr("Lot"), &e);
                    f();
                }
            }
        });
    }
    {
        let dialog = dialog.clone();
        let done = done.clone();
        later.connect_clicked(move |_| {
            dialog.close();
            once(&done);
        });
    }
    {
        let done = done.clone();
        dialog.connect_close_request(move |_| {
            // Fermé sans choisir, ou « Plus tard » : effacements bloqués.
            if done.borrow().is_some() {
                block(blocked.clone());
            }
            once(&done);
            glib::Propagation::Proceed
        });
    }
    dialog.present();
}

fn show_open_dialog(window: &ApplicationWindow, on_done: Box<dyn FnOnce()>) {
    let (dialog, content, buttons) = dialog_frame(window, &tr("Ouvrir un lot"));
    content.append(&note(&match scope_here() {
        LotScope::Machines => tr(
            "Un lot regroupe les machines traitées successivement avec cette clé. Les \
             certificats de chaque machine y sont enregistrés ; à la clôture, un certificat \
             groupé et un manifeste signé sont produits.",
        ),
        LotScope::Disks => tr(
            "Un lot regroupe les disques effacés sur ce poste, par sessions successives \
             (brancher, effacer, débrancher, recommencer). Les certificats de chaque disque y \
             sont enregistrés ; à la clôture, un certificat groupé et un manifeste signé sont \
             produits.",
        ),
    }));
    let operator_title = Label::new(Some(&tr("Opérateur du lot")));
    operator_title.set_xalign(0.0);
    content.append(&operator_title);
    let operator = Entry::new();
    operator.set_text(&settings::load().operator_name);
    content.append(&operator);
    let reference_title = Label::new(Some(&tr("Référence client (facultatif)")));
    reference_title.set_xalign(0.0);
    content.append(&reference_title);
    let reference = Entry::new();
    content.append(&reference);
    let status = Label::new(None);
    status.set_xalign(0.0);
    status.set_wrap(true);
    content.append(&status);

    let without = Button::with_label(&tr("Sans lot"));
    let open = Button::with_label(&tr("Ouvrir"));
    open.add_css_class("suggested-action");
    buttons.append(&without);
    buttons.append(&open);
    content.append(&buttons);

    let done: Done = Rc::new(RefCell::new(Some(on_done)));
    {
        let dialog = dialog.clone();
        let done = done.clone();
        without.connect_clicked(move |_| {
            dialog.close();
            once(&done);
        });
    }
    {
        let dialog = dialog.clone();
        let done = done.clone();
        open.connect_clicked(move |_| {
            let op = operator.text().trim().to_string();
            if op.is_empty() {
                status.set_text(&tr("Indiquez l'opérateur du lot."));
                return;
            }
            match Lot::open(
                &paths::lots_dir(),
                &op,
                reference.text().trim(),
                &certificate::software_line(),
                scope_here(),
            ) {
                Ok(lot) => {
                    // Premier lot sur la clé : l'opérateur est retenu pour
                    // les suivants (pré-rempli, modifiable dans les Réglages).
                    let mut saved = settings::load();
                    if saved.operator_name.is_empty() {
                        saved.operator_name = op.clone();
                        settings::save(&saved);
                    }
                    set_active(Some(lot));
                    dialog.close();
                    once(&done);
                }
                Err(e) => {
                    status.set_text(&trf("Lot ouvert impossible : {error}", &[("error", &e)]))
                }
            }
        });
    }
    {
        let done = done.clone();
        dialog.connect_close_request(move |_| {
            once(&done);
            glib::Propagation::Proceed
        });
    }
    dialog.present();
}

fn show_resume_dialog(
    window: &ApplicationWindow,
    lot: Lot,
    interrupted: usize,
    notices: Vec<String>,
    on_done: Box<dyn FnOnce()>,
) {
    let (dialog, content, buttons) = dialog_frame(window, &tr("Lot en cours"));
    let s = lot.state();
    content.append(&note(&trf(
        "Lot {id} — {operator} — {units}, ouvert le {date}",
        &[
            ("id", &s.id),
            ("operator", &s.operator),
            ("units", &units_text(&lot)),
            ("date", &s.opened_at),
        ],
    )));
    if !s.reference.is_empty() {
        content.append(&note(&trf(
            "Référence : {reference}",
            &[("reference", &s.reference)],
        )));
    }
    if interrupted > 0 {
        let text = match lot.state().scope {
            LotScope::Machines => count_text(
                interrupted,
                "{count} machine interrompue (coupure ou arrêt pendant l'effacement) : à \
                 refaire ou à consigner en échec.",
                "{count} machines interrompues (coupure ou arrêt pendant l'effacement) : à \
                 refaire ou à consigner en échec.",
            ),
            LotScope::Disks => count_text(
                interrupted,
                "{count} session interrompue (coupure ou arrêt pendant l'effacement) : \
                 disques à refaire ou à consigner en échec.",
                "{count} sessions interrompues (coupure ou arrêt pendant l'effacement) : \
                 disques à refaire ou à consigner en échec.",
            ),
        };
        let warn = note(&text);
        warn.add_css_class("host-notice");
        content.append(&warn);
    }
    for text in notices {
        let warn = note(&text);
        warn.add_css_class("host-notice");
        content.append(&warn);
    }
    let new_lot = Button::with_label(&tr("Nouveau lot"));
    new_lot.set_sensitive(false);
    new_lot.set_tooltip_text(Some(&tr("Clôturez d'abord le lot en cours")));
    let close = Button::with_label(&tr("Clôturer"));
    let resume = Button::with_label(&tr("Continuer"));
    resume.add_css_class("suggested-action");
    buttons.append(&new_lot);
    buttons.append(&close);
    buttons.append(&resume);
    content.append(&buttons);

    set_active(Some(lot));
    let done: Done = Rc::new(RefCell::new(Some(on_done)));
    {
        let dialog = dialog.clone();
        let done = done.clone();
        resume.connect_clicked(move |_| {
            dialog.close();
            once(&done);
        });
    }
    {
        let dialog = dialog.clone();
        let window = window.clone();
        let done = done.clone();
        close.connect_clicked(move |_| {
            dialog.close();
            let done = done.clone();
            let window_after = window.clone();
            close_dialog(
                &window,
                Some(Box::new(move || {
                    // Lot clôturé (ou clôture annulée) : proposer d'en ouvrir un
                    // s'il n'y en a plus, sinon continuer.
                    if is_active() {
                        once(&done);
                    } else if let Some(f) = done.borrow_mut().take() {
                        show_open_dialog(&window_after, f);
                    }
                })),
            );
        });
    }
    {
        let done = done.clone();
        dialog.connect_close_request(move |_| {
            once(&done);
            glib::Propagation::Proceed
        });
    }
    dialog.present();
}

/// Avant un effacement : si la machine est déjà dans le lot, demander
/// quoi faire ; puis `proceed`. Sans lot actif : `proceed` directement.
pub(super) fn check_before_erase(
    window: &ApplicationWindow,
    disks: &[Disk],
    proceed: Box<dyn FnOnce()>,
) {
    if !is_active() {
        proceed();
        return;
    }
    let machine = machine_identity();
    let identities = disk_identities(disks);
    let previous = with_active(|lot| {
        lot.find_previous(&machine, &identities)
            .map(|e| (e.id, e.status, e.started_at.clone()))
    })
    .flatten();
    let Some((id, status, at)) = previous else {
        PENDING_REPLACE.set(None);
        proceed();
        return;
    };
    let (dialog, content, buttons) = dialog_frame(window, &tr("Machine déjà dans le lot"));
    content.append(&note(&trf(
        "Cette machine figure déjà dans le lot : entrée n°{n} ({status}), le {date}.",
        &[
            ("n", &id.to_string()),
            ("status", &status_label(status)),
            ("date", &at),
        ],
    )));
    let cancel = Button::with_label(&tr("Annuler"));
    let add = Button::with_label(&tr("Ajouter quand même"));
    let replace = Button::with_label(&tr("Remplacer"));
    replace.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&add);
    buttons.append(&replace);
    content.append(&buttons);
    let proceed: Done = Rc::new(RefCell::new(Some(proceed)));
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
        let dialog = dialog.clone();
        let proceed = proceed.clone();
        add.connect_clicked(move |_| {
            PENDING_REPLACE.set(None);
            dialog.close();
            once(&proceed);
        });
    }
    {
        let dialog = dialog.clone();
        replace.connect_clicked(move |_| {
            PENDING_REPLACE.set(Some(id));
            dialog.close();
            once(&proceed);
        });
    }
    dialog.present();
}

/// Au lancement effectif : écrit l'entrée machine dans le journal du lot
/// (avant le premier bloc effacé). Erreur : le lot ne peut pas être écrit,
/// l'effacement ne doit pas être lancé (texte pour l'opérateur).
pub(super) fn register_start(disks: &[Disk]) -> Result<(), String> {
    if let Some(text) = start_blocked() {
        PENDING_REPLACE.set(None);
        return Err(text);
    }
    if !is_active() {
        return Ok(());
    }
    let session_id = certificate::current_session()
        .map(|s| s.certificate_id)
        .unwrap_or_default();
    let machine = machine_identity();
    let identities = disk_identities(disks);
    let result = with_active(|lot| {
        let id = lot.start_machine(machine, identities, &session_id)?;
        if let Some(old) = PENDING_REPLACE.take() {
            lot.replace(old, id)?;
        }
        Ok::<u32, String>(id)
    });
    let outcome = match result {
        Some(Ok(id)) => {
            CURRENT_ENTRY.set(Some(id));
            Ok(())
        }
        Some(Err(e)) => {
            fail(&e);
            Err(broken_text().unwrap_or(e))
        }
        None => Ok(()),
    };
    refresh_banner();
    outcome
}

/// En fin de lancement : certificats de la machine (une page par disque,
/// opérateur du lot) dans le dossier du lot, puis entrée conclue avec les
/// certificats des seuls disques de ce lancement (`launched`) : une relance
/// ne rattache pas une seconde fois les disques d'un lancement précédent.
pub(super) fn register_end(window: &ApplicationWindow, status: &Label, launched: &[String]) {
    let Some(entry) = CURRENT_ENTRY.take() else {
        return;
    };
    let Some(session) = certificate::current_session() else {
        return;
    };
    let Some((operator, dir)) =
        with_active(|lot| (lot.state().operator.clone(), lot.certificates_dir()))
    else {
        return;
    };
    let finished: Vec<String> = session
        .disks
        .iter()
        .filter(|d| d.is_finished())
        .map(|d| d.disk_name.clone())
        .collect();
    let this_launch: Vec<&certificate::DiskOperationRecord> = session
        .disks
        .iter()
        .filter(|d| d.is_finished() && launched.contains(&d.disk_name))
        .collect();
    let all_ok = !this_launch.is_empty() && this_launch.iter().all(|d| d.is_success());
    let outcome = if all_ok {
        EntryStatus::Finished
    } else {
        EntryStatus::Failed
    };
    let launched: Vec<String> = launched.to_vec();
    if this_launch.is_empty() {
        if let Some(Err(e)) = with_active(|lot| lot.finish_machine(entry, outcome, Vec::new())) {
            fail(&e);
            show_error_dialog(window, &tr("Lot"), &broken_text().unwrap_or(e));
        }
        refresh_banner();
        return;
    }
    status.set_text(&tr("Certificats du lot en cours de génération…"));
    let pdf_guard = crate::busy::begin(crate::busy::BusyKind::Pdf);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(certificate::render_pdf_bundle_in(
            &dir,
            &session,
            &finished,
            &operator,
            CertificatePdfMode::PerDisk,
        ));
    });
    let window = window.clone();
    let status = status.clone();
    glib::timeout_add_local(Duration::from_millis(150), move || {
        // Garde libérée avec le minuteur (fin de la génération).
        let _pdf = &pdf_guard;
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => Err("génération interrompue".into()),
        };
        let refs: Vec<CertificateRef> = match &result {
            Ok(exported) => certificate_refs(&exported.signed, &launched),
            Err(_) => Vec::new(),
        };
        let recorded = with_active(|lot| {
            let st = if result.is_ok() {
                outcome
            } else {
                EntryStatus::Failed
            };
            lot.finish_machine(entry, st, refs.clone())
                .map(|()| lot.id().to_string())
        });
        match (result, recorded) {
            (Ok(_), Some(Ok(id))) => {
                // Certificats au lot, entrée conclue au journal : la
                // progression de la session n'a plus rien à sauver.
                certificate::discard_progress();
                status.set_text(&trf(
                    "Machine enregistrée au lot {id} ({certificates})",
                    &[
                        ("id", &id),
                        (
                            "certificates",
                            &count_text(refs.len(), "{count} certificat", "{count} certificats"),
                        ),
                    ],
                ))
            }
            (_, Some(Err(e))) => {
                // Entrée non conclue : le lot ne suit plus les effacements.
                status.set_text("");
                fail(&e);
                show_error_dialog(&window, &tr("Lot"), &broken_text().unwrap_or(e));
            }
            (Err(e), _) => {
                status.set_text("");
                show_error_dialog(
                    &window,
                    &tr("Lot"),
                    &trf(
                        "Enregistrement au lot impossible : {error}",
                        &[("error", &e)],
                    ),
                );
            }
            (Ok(_), None) => status.set_text(""),
        }
        refresh_banner();
        glib::ControlFlow::Break
    });
}

// ── Clôture ─────────────────────────────────────────────────────────────────

struct ClosureReport {
    lot_id: String,
    pdf: PathBuf,
    manifest: PathBuf,
    archived: PathBuf,
    exported_to: Option<PathBuf>,
    export_error: Option<String>,
    /// Poste : dossier choisi indisponible, livrables copiés dans le
    /// dossier par défaut.
    output_fallback: Option<String>,
    /// Certificats signés par une autre clé que le manifeste (« fichier
    /// (clé) ») : SecMet Regroupement refusera ce lot.
    foreign_signers: Vec<String>,
}

/// Travail de clôture, hors du fil GTK. Rend le lot en cas d'échec pour
/// qu'il redevienne actif.
fn close_lot_work(mut lot: Lot) -> Result<ClosureReport, Box<(Option<Lot>, String)>> {
    type Done = (
        PathBuf,
        PathBuf,
        Option<PathBuf>,
        Option<String>,
        Option<String>,
        Vec<String>,
    );
    let result = (|| -> Result<Done, String> {
        let dir = lot.certificates_dir();
        let identity = certificate::signing_identity()?;
        let signer = identity.public_key_hex();
        let mut foreign: Vec<String> = Vec::new();
        let mut signed: Vec<SignedAttestation> = Vec::new();
        for r in lot.certificates() {
            let path = dir.join(&r.file);
            let text =
                fs::read_to_string(&path).map_err(|e| format!("{} : {e}", path.display()))?;
            let envelope: SignedAttestation =
                serde_json::from_str(&text).map_err(|e| format!("{} : {e}", path.display()))?;
            let digest = manifest::envelope_sha256(&envelope).map_err(|e| e.to_string())?;
            if digest != r.sha256 {
                return Err(trf(
                    "{file} : empreinte différente du journal du lot",
                    &[("file", &r.file)],
                ));
            }
            // Le manifeste est signé par la clé de ce poste : un certificat
            // d'une autre clé (clé de signature remplacée en cours de lot)
            // fera refuser le lot par SecMet Regroupement. La clôture n'est
            // pas refusée (l'ancienne clé est perdue, ces certificats ne
            // peuvent plus être signés à nouveau ; le lot reste un livrable
            // à lui seul), mais l'opérateur est prévenu (audit de sécurité
            // du 2026-12-07, L1 : rien ne le signalait).
            if envelope.public_key != signer {
                foreign.push(format!("{} ({})", r.file, envelope.key_id));
            }
            signed.push(envelope);
        }
        if signed.is_empty() {
            return Err(tr("Aucun certificat dans ce lot : clôture impossible."));
        }
        let lot_id = lot.id().to_string();
        // Une seule date de clôture : « Généré le » du PDF et manifeste.
        let closed_at = crate::clock::stamp();
        let exported = export::export_signed_lot(
            &dir,
            &format!("{lot_id}-lot.pdf"),
            &signed,
            &lot_id,
            pdf_logo::current_jpeg().as_deref(),
            certificate::pdf_lang(i18n::current()),
            &closed_at,
        )
        .map_err(|e| e.to_string())?;
        let s = lot.state().clone();
        let payload = manifest::LotManifest {
            version: manifest::SCHEMA_VERSION,
            lot_id: lot_id.clone(),
            operator: s.operator,
            reference: s.reference,
            opened_at: s.opened_at,
            closed_at,
            software: certificate::software_line(),
            machines: lot.machines_count(),
            certificates: signed
                .iter()
                .map(manifest::entry_for)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?,
            journal_sha256: lot.journal_sha256()?,
        };
        let signed_manifest =
            manifest::sign_manifest(&identity, &payload).map_err(|e| e.to_string())?;
        let manifest_json =
            serde_json::to_string_pretty(&signed_manifest).map_err(|e| e.to_string())?;
        let manifest_path = lot.dir().join(format!("{lot_id}-manifest.json"));
        lot::write_atomic_sync(&manifest_path, manifest_json.as_bytes())?;
        // Clé publique qui a signé le lot, à inscrire chez le client
        // (`trusted-keys`) : même contenu que `attestation-key.pub`.
        let key = lot::PublicKeyInfo::from_hex(&identity.public_key_hex())
            .ok_or_else(|| tr("Clé publique de signature illisible."))?;
        lot::write_public_key_file(lot.dir(), &key)?;
        lot.close(&sha256_hex(manifest_json.as_bytes()))?;

        // Livrables : PDF groupé, JSON du lot, et pour chaque certificat du
        // manifeste son attestation et le PDF de sa session (avec le numéro
        // de série du portable sur la clé), manifeste et clé publique, rangés
        // en groupe/, certificats/, preuves/. Les entrées remplacées restent
        // dans l'archive seulement.
        let deliverables = lot::deliverables(&lot)?;
        // Livrables copiés dans `<sortie>/<LOT>/` (non bloquant) :
        // - depuis la clé, sur sa partition d'export (absente : rien) ; une
        //   clé SecMet branchée sur un poste n'est qu'un disque parmi
        //   d'autres ;
        // - sur un poste, dans le dossier de sortie des certificats.
        let (target, output_fallback) = if crate::output::applies() {
            let output = crate::output::resolve();
            let note = output.fallback_note();
            (Some(output.dir), note)
        } else {
            (lot::export_mount_on_key(), None)
        };
        let (exported_to, export_error) = match target {
            None => (None, None),
            Some(mount) => match lot::copy_to_export(&mount, &lot_id, &deliverables) {
                Ok(target) => (Some(target), None),
                Err(e) => (None, Some(e)),
            },
        };
        Ok((
            exported.pdf,
            manifest_path,
            exported_to,
            export_error,
            output_fallback,
            foreign,
        ))
    })();
    match result {
        Ok((pdf, manifest_path, exported_to, export_error, output_fallback, foreign)) => {
            let old_dir = lot.dir().to_path_buf();
            match lot.archive(&paths::archive_dir()) {
                Ok(archived) => {
                    let relocate = |p: &PathBuf| match p.strip_prefix(&old_dir) {
                        Ok(rel) => archived.join(rel),
                        Err(_) => p.clone(),
                    };
                    Ok(ClosureReport {
                        lot_id: archived
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        pdf: relocate(&pdf),
                        manifest: relocate(&manifest_path),
                        archived,
                        exported_to,
                        export_error,
                        output_fallback,
                        foreign_signers: foreign,
                    })
                }
                // Clôturé sur disque mais pas archivé : le lot est rechargé tel quel
                // s'il est lisible ; l'erreur est affichée dans tous les cas.
                Err(e) => Err(Box::new((Lot::load(&old_dir).ok(), e))),
            }
        }
        Err(e) => Err(Box::new((Some(lot), e))),
    }
}

/// Livrables d'un lot clôturé (archivé en `archived`) copiés là où la
/// clôture les copie : dossier de sortie sur un poste, partition d'export
/// sur la clé (absente : `None`).
fn export_closed(archived: &std::path::Path, lot_id: &str) -> Result<Option<PathBuf>, String> {
    let lot = Lot::load(archived)?;
    let deliverables = lot::deliverables(&lot)?;
    let target = if crate::output::applies() {
        Some(crate::output::resolve().dir)
    } else {
        lot::export_mount_on_key()
    };
    match target {
        None => Ok(None),
        Some(mount) => lot::copy_to_export(&mount, lot_id, &deliverables).map(Some),
    }
}

/// Recopie sur la partition d'export les lots clôturés qui n'y sont pas
/// (`only` : ce lot, même s'il y est déjà). Texte pour l'opérateur.
pub(super) fn export_archived_text(only: Option<&str>) -> String {
    let Some(mount) = lot::export_mount_on_key() else {
        return tr("Partition d'export absente (SECMET-EXP) : rien n'a été copié.");
    };
    let sync = lot::export_archived(&paths::archive_dir(), &mount, only);
    let mut parts = vec![trf(
        "{copied}, {present} sur {mount}",
        &[
            (
                "copied",
                &count_text(
                    sync.copied.len(),
                    "{count} lot copié",
                    "{count} lots copiés",
                ),
            ),
            (
                "present",
                &count_text(
                    sync.present.len(),
                    "{count} déjà présent",
                    "{count} déjà présents",
                ),
            ),
            ("mount", &mount.display().to_string()),
        ],
    )];
    for (id, e) in &sync.errors {
        parts.push(format!("{id} : {e}"));
    }
    parts.join("\n")
}

/// Dialogue de clôture ; `after` est appelé une fois le lot clôturé ou la
/// clôture annulée.
pub(super) fn close_dialog(window: &ApplicationWindow, after: Option<Box<dyn FnOnce()>>) {
    let after: Done = Rc::new(RefCell::new(after));
    let Some(summary) = with_active(|lot| {
        let s = lot.state();
        let count = |st: EntryStatus| s.entries.iter().filter(|e| e.status == st).count();
        (
            s.id.clone(),
            units_text(lot),
            lot.certificates().len(),
            count(EntryStatus::Failed),
            count(EntryStatus::Interrupted),
        )
    }) else {
        once(&after);
        return;
    };
    let (id, units, certificates, failed, interrupted) = summary;
    let (dialog, content, buttons) = dialog_frame(window, &tr("Clôturer le lot"));
    let key = if paths::dedicated_data_dir() {
        "Lot {id} : {units}, {certificates}, {failed} en échec, \
         {interrupted}.\n\nLa clôture produit le certificat groupé et le \
         manifeste signé, copie les livrables sur la partition d'export si elle est présente, \
         puis archive le lot. Plus rien ne pourra y être ajouté."
    } else {
        "Lot {id} : {units}, {certificates}, {failed} en échec, \
         {interrupted}.\n\nLa clôture produit le certificat groupé et le \
         manifeste signé, copie les livrables dans le dossier des certificats, \
         puis archive le lot. Plus rien ne pourra y être ajouté."
    };
    content.append(&note(&trf(
        key,
        &[
            ("id", &id),
            ("units", &units),
            (
                "certificates",
                &count_text(certificates, "{count} certificat", "{count} certificats"),
            ),
            ("failed", &failed.to_string()),
            (
                "interrupted",
                &count_text(interrupted, "{count} interrompue", "{count} interrompues"),
            ),
        ],
    )));
    let cancel = Button::with_label(&tr("Annuler"));
    buttons.append(&cancel);
    {
        let dialog = dialog.clone();
        let after = after.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
            once(&after);
        });
    }
    // Sans certificat il n'y a rien à grouper ni à signer : le lot ne se
    // clôture pas, il s'abandonne (journalisé, archivé tel quel).
    if certificates == 0 {
        let warn = note(&tr(
            "Aucun disque effacé dans ce lot : il ne peut pas être clôturé (pas de certificat \
             groupé), mais il peut être abandonné. Le lot est alors archivé tel quel, avec son \
             journal, sans certificat ni manifeste ; ses entrées en échec ou interrompues y \
             restent consignées.",
        ));
        warn.add_css_class("host-notice");
        content.append(&warn);
        let abandon = Button::with_label(&tr("Abandonner le lot"));
        abandon.add_css_class("destructive-action");
        buttons.append(&abandon);
        content.append(&buttons);
        {
            let dialog = dialog.clone();
            let window = window.clone();
            abandon.connect_clicked(move |btn| {
                btn.set_sensitive(false);
                dialog.close();
                abandon_active(&window);
                once(&after);
            });
        }
        dialog.present();
        return;
    }
    let confirm = Button::with_label(&tr("Clôturer"));
    confirm.add_css_class("destructive-action");
    buttons.append(&confirm);
    content.append(&buttons);
    {
        let dialog = dialog.clone();
        let window = window.clone();
        let after = after.clone();
        confirm.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            dialog.close();
            // Intégrité des certificats avant de retirer le lot de la session.
            match with_active(|lot| stale_certificates(lot)) {
                None => once(&after),
                Some(Err(e)) => {
                    show_error_dialog(
                        &window,
                        &tr("Lot"),
                        &trf("Clôture impossible : {error}", &[("error", &e)]),
                    );
                    once(&after);
                }
                Some(Ok(stale)) if stale.is_empty() => take_and_close(&window, after.clone()),
                Some(Ok(stale)) => stale_dialog(&window, stale, after.clone()),
            }
        });
    }
    dialog.present();
}

/// Retire le lot de la session et lance la clôture.
fn take_and_close(window: &ApplicationWindow, after: Done) {
    match ACTIVE.with(|a| a.borrow_mut().take()) {
        Some(lot) => run_closure(window, lot, after),
        None => once(&after),
    }
}

/// Abandonne le lot actif (aucun certificat) : journal, archive, compte
/// rendu. Rapide (pas de PDF ni de manifeste), donc sur le fil GTK. En cas
/// d'échec le lot reste actif, ou est rechargé tel quel s'il est abandonné
/// sur disque mais pas archivé.
fn abandon_active(window: &ApplicationWindow) {
    let Some(mut lot) = ACTIVE.with(|a| a.borrow_mut().take()) else {
        return;
    };
    if let Err(e) = lot.abandon() {
        set_active(Some(lot));
        show_error_dialog(
            window,
            &tr("Lot"),
            &trf("Abandon impossible : {error}", &[("error", &e)]),
        );
        return;
    }
    let old_dir = lot.dir().to_path_buf();
    match lot.archive(&paths::archive_dir()) {
        Ok(archived) => {
            set_active(None);
            let text = trf(
                "Lot abandonné sans certificat ; son journal est conservé.\nArchive : {dir}",
                &[("dir", &archived.display().to_string())],
            );
            show_closed_dialog(window, &tr("Lot abandonné"), &text, archived, None);
        }
        Err(e) => {
            set_active(Lot::load(&old_dir).ok());
            show_error_dialog(
                window,
                &tr("Lot"),
                &trf("Abandon impossible : {error}", &[("error", &e)]),
            );
        }
    }
}

/// Certificats régénérés après enregistrement : l'opérateur choisit de
/// les enregistrer à nouveau (journalisé) puis de clôturer, ou renonce.
fn stale_dialog(window: &ApplicationWindow, stale: Vec<StaleCertificate>, after: Done) {
    let (dialog, content, buttons) = dialog_frame(window, &tr("Certificats régénérés"));
    let list: Vec<String> = stale.iter().map(|s| format!("• {}", s.file)).collect();
    content.append(&note(&trf(
        plural_key(
            stale.len(),
            "{count} certificat a été régénéré après son enregistrement au lot \
             (bouton « Générer le PDF ») :\n{list}\n\nIl est signé par la clé de ce poste et \
             désigne la même machine. L'enregistrer à nouveau au journal du lot, puis \
             clôturer ?",
            "{count} certificats ont été régénérés après leur enregistrement au lot \
             (bouton « Générer le PDF ») :\n{list}\n\nIls sont signés par la clé de ce poste et \
             désignent les mêmes machines. Les enregistrer à nouveau au journal du lot, puis \
             clôturer ?",
        ),
        &[
            ("count", &stale.len().to_string()),
            ("list", &list.join("\n")),
        ],
    )));
    let cancel = Button::with_label(&tr("Annuler"));
    let confirm = Button::with_label(&tr("Enregistrer et clôturer"));
    confirm.add_css_class("destructive-action");
    buttons.append(&cancel);
    buttons.append(&confirm);
    content.append(&buttons);
    {
        let dialog = dialog.clone();
        let after = after.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
            once(&after);
        });
    }
    {
        let dialog = dialog.clone();
        let window = window.clone();
        confirm.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            dialog.close();
            let recorded = with_active(|lot| {
                stale
                    .iter()
                    .try_for_each(|s| lot.update_certificate(s.entry, &s.certificate_id, &s.sha256))
            });
            match recorded {
                Some(Ok(())) => take_and_close(&window, after.clone()),
                Some(Err(e)) => {
                    show_error_dialog(
                        &window,
                        &tr("Lot"),
                        &trf("Clôture impossible : {error}", &[("error", &e)]),
                    );
                    once(&after);
                }
                None => once(&after),
            }
        });
    }
    dialog.present();
}

fn run_closure(window: &ApplicationWindow, lot: Lot, after: Done) {
    let close_guard = crate::busy::begin(crate::busy::BusyKind::LotClose);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(close_lot_work(lot));
    });
    // Plusieurs secondes (PDF groupé, manifeste, copie sur la clé) : une
    // roue d'attente, sinon l'interface semble figée.
    let busy = busy_dialog(
        window,
        &tr("Clôture du lot"),
        &tr("Clôture en cours : certificat groupé, manifeste signé, copie des livrables…"),
    );
    let window = window.clone();
    let mut close_guard = Some(close_guard);
    glib::timeout_add_local(Duration::from_millis(150), move || {
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                close_guard.take();
                busy.close();
                once(&after);
                return glib::ControlFlow::Break;
            }
        };
        busy.close();
        // Clôture terminée (lot archivé ou rendu actif) avant `after` :
        // les Réglages qui attendent la clôture voient l'état final.
        close_guard.take();
        match result {
            Ok(report) => {
                set_active(None);
                let on_key = paths::dedicated_data_dir();
                let retry =
                    (on_key && report.export_error.is_some()).then(|| report.lot_id.clone());
                let details = trf(
                    "Certificat groupé : {pdf}\nManifeste signé : {manifest}\nArchive : {dir}",
                    &[
                        ("pdf", &report.pdf.display().to_string()),
                        ("manifest", &report.manifest.display().to_string()),
                        ("dir", &report.archived.display().to_string()),
                    ],
                );
                // Sur un poste, l'endroit où récupérer les livrables d'abord ;
                // les chemins internes (archive cachée) ensuite.
                let mut text = String::new();
                if !report.foreign_signers.is_empty() {
                    text.push_str(&trf(
                        "⚠ Certificats signés par une autre clé que celle de ce poste (clé de \
                         signature remplacée pendant le lot) :\n{list}\nLe lot est clôturé et \
                         son certificat groupé reste valable seul, mais SecMet Regroupement le \
                         refusera.",
                        &[("list", &report.foreign_signers.join("\n"))],
                    ));
                    text.push_str("\n\n");
                }
                if let Some(note) = &report.output_fallback {
                    text.push_str(note);
                    text.push_str("\n\n");
                }
                let copy_line = match (&report.exported_to, &report.export_error) {
                    (Some(dir), _) if !on_key => trf(
                        "Livrables copiés dans : {dir}",
                        &[("dir", &dir.display().to_string())],
                    ),
                    (None, Some(e)) if !on_key => {
                        trf("Copie des livrables impossible : {error}", &[("error", e)])
                    }
                    (Some(dir), _) => trf(
                        "Copié sur la partition d'export : {dir}",
                        &[("dir", &dir.display().to_string())],
                    ),
                    (None, Some(e)) => trf(
                        "Copie sur la partition d'export impossible : {error}",
                        &[("error", e)],
                    ),
                    (None, None) if on_key => {
                        tr("Partition d'export absente (SECMET-EXP) : rien n'a été copié.")
                    }
                    (None, None) => tr("Livrables dans l'archive du lot."),
                };
                if on_key {
                    text.push_str(&details);
                    text.push_str("\n\n");
                    text.push_str(&copy_line);
                } else {
                    text.push_str(&copy_line);
                    text.push_str("\n\n");
                    text.push_str(&details);
                }
                let folder = report
                    .exported_to
                    .clone()
                    .unwrap_or_else(|| report.archived.clone());
                show_closed_dialog(&window, &tr("Lot clôturé"), &text, folder, retry);
            }
            Err(boxed) => {
                let (lot, e) = *boxed;
                set_active(lot);
                show_error_dialog(
                    &window,
                    &tr("Lot"),
                    &trf("Clôture impossible : {error}", &[("error", &e)]),
                );
            }
        }
        once(&after);
        glib::ControlFlow::Break
    });
}

/// Résultat de la clôture, avec un accès direct aux livrables (export si
/// copié, sinon archive). `retry_export` : lot dont la copie sur la
/// partition d'export a échoué, à retenter depuis l'archive.
fn show_closed_dialog(
    window: &ApplicationWindow,
    title: &str,
    text: &str,
    folder: PathBuf,
    retry_export: Option<String>,
) {
    let (dialog, content, buttons) = dialog_frame(window, title);
    content.append(&note(text));
    let status = Label::new(None);
    status.set_xalign(0.0);
    status.set_wrap(true);
    content.append(&status);
    if let Some(lot_id) = retry_export {
        let retry = Button::with_label(&tr("Réessayer la copie sur la partition d'export"));
        buttons.append(&retry);
        let status = status.clone();
        retry.connect_clicked(move |_| {
            status.set_text(&export_archived_text(Some(&lot_id)));
        });
    }
    let open = Button::with_label(&tr("Ouvrir le dossier"));
    let ok = Button::with_label(&tr("Valider"));
    ok.add_css_class("suggested-action");
    buttons.append(&open);
    buttons.append(&ok);
    content.append(&buttons);
    open.connect_clicked(move |_| {
        if let Err(e) = certificate::open_folder(&folder) {
            status.set_text(&e);
        }
    });
    {
        let dialog = dialog.clone();
        ok.connect_clicked(move |_| dialog.close());
    }
    dialog.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_disk(name: &str, serial: &str) -> DiskIdentity {
        DiskIdentity {
            name: name.into(),
            model: "Test".into(),
            serial: serial.into(),
            size_bytes: None,
        }
    }

    fn session_record(
        name: &str,
        serial: &str,
        done: bool,
        ok: bool,
    ) -> certificate::DiskOperationRecord {
        let mut rec = certificate::tests::record(name, ok);
        rec.serial_number = serial.into();
        if !done {
            rec.finished_at = None;
        }
        rec
    }

    fn fake_refs(
        _dir: &std::path::Path,
        session: &certificate::SessionReport,
        names: &[String],
        operator: &str,
    ) -> Result<Vec<CertificateRef>, String> {
        assert_eq!(operator, "Jean");
        Ok(names
            .iter()
            .map(|n| CertificateRef {
                certificate_id: format!("{}-{n}", session.certificate_id),
                file: format!("{}-{n}.json", session.certificate_id),
                sha256: "00".into(),
            })
            .collect())
    }

    /// Lot avec une entrée « en cours » sur trois disques, et la
    /// progression de sa session : `done` disques terminés.
    fn lot_with_interrupted_launch(
        root: &std::path::Path,
        records: Vec<certificate::DiskOperationRecord>,
    ) -> (Lot, u32) {
        let mut lot =
            Lot::open(root, "Jean", "", "secmet test", crate::lot::LotScope::Disks).unwrap();
        let entry = lot
            .start_machine(
                crate::lot::MachineIdentity::default(),
                vec![
                    entry_disk("sda", "A"),
                    entry_disk("sdb", "B"),
                    entry_disk("sdc", "C"),
                ],
                "SEC-TEST-0001",
            )
            .unwrap();
        let session = certificate::tests::session_with(records);
        certificate::save_progress_in(&lot.sessions_dir(), &session).unwrap();
        (lot, entry)
    }

    #[test]
    fn finished_disks_of_an_interrupted_launch_are_attached_to_the_lot() {
        let tmp = tempfile::tempdir().unwrap();
        // Plantage pendant le troisième disque : deux terminés, un en cours.
        let (mut lot, entry) = lot_with_interrupted_launch(
            tmp.path(),
            vec![
                session_record("sda", "A", true, true),
                session_record("sdb", "B", true, true),
                session_record("sdc", "C", false, true),
            ],
        );
        let out = recover_interrupted_entries(&mut lot, fake_refs);
        assert_eq!(
            out,
            RecoveredEntries {
                certificates: 2,
                errors: vec![]
            }
        );
        let e = &lot.state().entries[0];
        assert_eq!(e.id, entry);
        // Un disque n'a pas fini : l'entrée est en échec, avec ses deux
        // certificats ; plus rien à passer « interrompu ».
        assert_eq!(e.status, EntryStatus::Failed);
        let ids: Vec<&str> = e
            .certificates
            .iter()
            .map(|c| c.certificate_id.as_str())
            .collect();
        assert_eq!(ids, ["SEC-TEST-0001-sda", "SEC-TEST-0001-sdb"]);
        assert!(lot.mark_interrupted().unwrap().is_empty());
        // La progression est retirée : rien n'est rattaché deux fois.
        assert!(
            certificate::interrupted_session_in(&lot.sessions_dir(), "SEC-TEST-0001").is_none()
        );
        // Le journal relu donne le même état.
        let again = Lot::load(lot.dir()).unwrap();
        assert_eq!(again.state().entries[0].certificates.len(), 2);
    }

    #[test]
    fn a_launch_cut_after_its_last_disk_is_finished() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut lot, _) = lot_with_interrupted_launch(
            tmp.path(),
            vec![
                session_record("sda", "A", true, true),
                session_record("sdb", "B", true, true),
                session_record("sdc", "C", true, true),
            ],
        );
        let out = recover_interrupted_entries(&mut lot, fake_refs);
        assert_eq!(out.certificates, 3);
        assert_eq!(lot.state().entries[0].status, EntryStatus::Finished);
    }

    #[test]
    fn nothing_finished_or_a_failed_rendering_leaves_the_entry_interrupted() {
        // Aucun disque terminé : rien à rattacher.
        let tmp = tempfile::tempdir().unwrap();
        let (mut lot, _) =
            lot_with_interrupted_launch(tmp.path(), vec![session_record("sda", "A", false, true)]);
        assert_eq!(
            recover_interrupted_entries(&mut lot, fake_refs),
            RecoveredEntries::default()
        );
        assert_eq!(lot.mark_interrupted().unwrap().len(), 1);

        // Génération impossible (clé de signature absente, par exemple) :
        // l'erreur est rapportée, l'entrée passe « interrompue », la
        // progression reste sur le disque.
        let tmp = tempfile::tempdir().unwrap();
        let (mut lot, _) =
            lot_with_interrupted_launch(tmp.path(), vec![session_record("sda", "A", true, true)]);
        let out = recover_interrupted_entries(&mut lot, |_, _, _, _| Err("clé absente".into()));
        assert_eq!(out.certificates, 0);
        assert_eq!(out.errors, ["session SEC-TEST-0001 : clé absente"]);
        assert_eq!(lot.mark_interrupted().unwrap().len(), 1);
        assert!(
            certificate::interrupted_session_in(&lot.sessions_dir(), "SEC-TEST-0001").is_some()
        );
    }

    #[test]
    fn only_the_disks_of_the_entry_are_attached() {
        // Relance dans la même session : la progression porte aussi le
        // disque d'un lancement précédent (sdz), et un autre disque passé
        // sous le nom d'un disque de l'entrée (sdb, autre série).
        let tmp = tempfile::tempdir().unwrap();
        let (mut lot, _) = lot_with_interrupted_launch(
            tmp.path(),
            vec![
                session_record("sdz", "Z", true, true),
                session_record("sda", "A", true, false),
                session_record("sdb", "AUTRE", true, true),
            ],
        );
        let out = recover_interrupted_entries(&mut lot, fake_refs);
        assert_eq!(out.certificates, 1);
        let e = &lot.state().entries[0];
        assert_eq!(e.status, EntryStatus::Failed);
        assert_eq!(e.certificates[0].certificate_id, "SEC-TEST-0001-sda");
    }

    #[test]
    fn a_regenerated_certificate_must_describe_a_disk_of_the_entry() {
        let entry = vec![DiskIdentity {
            name: "sdb".into(),
            model: "M".into(),
            serial: "SN-A".into(),
            size_bytes: None,
        }];
        let mut facts = secmet_attest::model::DiskFacts {
            name: "sdb".into(),
            serial: "SN-A".into(),
            ..Default::default()
        };
        assert!(same_disk_as_entry(&facts, &entry));
        // Un autre disque passé sous le même nom.
        facts.serial = "SN-B".into();
        assert!(!same_disk_as_entry(&facts, &entry));
        facts.serial = "SN-A".into();
        facts.name = "sdc".into();
        assert!(!same_disk_as_entry(&facts, &entry));
        // Série inconnue à l'enregistrement : le nœud seul.
        let unknown = vec![DiskIdentity {
            name: "sdc".into(),
            ..DiskIdentity::default()
        }];
        assert!(same_disk_as_entry(&facts, &unknown));
    }
}
