//! Génération et ouverture du certificat PDF.
use gtk4::prelude::*;
use gtk4::{
    ApplicationWindow, Box as GtkBox, Button, ButtonsType, CheckButton, Dialog, DialogFlags, Entry,
    Label, MessageDialog, MessageType, Orientation, ResponseType, ScrolledWindow,
};
use std::cell::Cell;
use std::rc::Rc;

use crate::certificate;
use crate::i18n::{tr, trf};
use crate::lot;

use super::app_theme::apply_color_scheme_class;
use super::auth::authorize_for_action;
use super::dialogs::show_error_dialog;

pub(super) fn update_pdf_button_state(pdf_button: &Button) {
    pdf_button.set_sensitive(certificate::session_ready_for_pdf());
}

pub(super) fn show_pdf_generation_dialog(
    parent: &ApplicationWindow,
    global_status: &Label,
    smart_auth_ok: &Rc<Cell<bool>>,
) {
    // Clé de signature perdue : l'opérateur décide d'abord ; le dialogue de
    // génération se rouvre si une nouvelle clé est créée.
    {
        let parent_again = parent.clone();
        let status_again = global_status.clone();
        let auth_again = smart_auth_ok.clone();
        if !super::signing_key_ui::ensure_signing_key(parent, move || {
            show_pdf_generation_dialog(&parent_again, &status_again, &auth_again)
        }) {
            return;
        }
    }
    let session = match certificate::current_session() {
        Some(s) if certificate::session_ready_for_pdf() => s,
        _ => {
            show_error_dialog(
                parent,
                &tr("Certificat PDF"),
                &tr("Aucune session terminée n'est disponible pour générer un certificat."),
            );
            return;
        }
    };
    // Mode lot : les certificats de la machine sont déjà produits et
    // enregistrés ; les régénérer écraserait les fichiers du lot.
    if let Some(count) = super::lot_ui::session_registered(&session.certificate_id) {
        super::lot_ui::show_already_registered_dialog(parent, count);
        return;
    }

    let dialog = Dialog::builder()
        .title(tr("Générer le certificat PDF"))
        .modal(true)
        .transient_for(parent)
        .build();
    apply_color_scheme_class(&dialog);

    let content = GtkBox::new(Orientation::Vertical, 8);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);

    let operator_label = Label::new(Some(&tr("Nom de l'opérateur")));
    operator_label.set_halign(gtk4::Align::Start);
    content.append(&operator_label);

    let operator_entry = Entry::new();
    operator_entry.set_placeholder_text(Some(&tr("Votre nom")));
    operator_entry.set_text(&crate::settings::load().operator_name);
    operator_entry.set_hexpand(true);
    content.append(&operator_entry);

    let format_frame = GtkBox::new(Orientation::Vertical, 4);
    format_frame.add_css_class("secmet-section-frame");
    format_frame.set_margin_top(4);

    let format_label = Label::new(Some(&tr("Format du certificat")));
    format_label.set_halign(gtk4::Align::Start);
    format_label.set_margin_top(8);
    format_label.set_margin_start(10);
    format_label.set_margin_end(10);

    let format_box = GtkBox::new(Orientation::Vertical, 4);
    format_box.set_margin_start(10);
    format_box.set_margin_end(10);
    format_box.set_margin_bottom(8);
    // Choix exclusif : boutons radio (CheckButton groupés).
    let mode_per_disk = CheckButton::with_label(&tr("Une page par disque"));
    mode_per_disk.set_active(true);
    let mode_grouped = CheckButton::with_label(&tr("Certificat groupé (lot)"));
    mode_grouped.set_group(Some(&mode_per_disk));
    format_box.append(&mode_per_disk);
    format_box.append(&mode_grouped);
    format_frame.append(&format_label);
    format_frame.append(&format_box);
    content.append(&format_frame);

    let hint = Label::new(Some(&tr(
        "Cochez les disques à inclure. Individuel : une page par disque dans le PDF. \
         Groupé : un certificat unique avec tableau de lot (plusieurs pages si nécessaire).",
    )));
    hint.set_wrap(true);
    hint.set_margin_top(8);
    content.append(&hint);

    let list_frame = GtkBox::new(Orientation::Vertical, 0);
    list_frame.add_css_class("secmet-section-frame");
    list_frame.set_vexpand(true);

    let scroll = ScrolledWindow::builder()
        .min_content_height(180)
        .vexpand(true)
        .build();
    scroll.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    let list_box = GtkBox::new(Orientation::Vertical, 6);
    list_box.set_margin_top(8);
    list_box.set_margin_bottom(8);
    list_box.set_margin_start(10);
    list_box.set_margin_end(10);
    scroll.set_child(Some(&list_box));
    list_frame.append(&scroll);
    content.append(&list_frame);

    let mut checkboxes: Vec<(String, CheckButton)> = Vec::new();
    for rec in session.disks.iter().filter(|d| d.is_finished()) {
        let label = format!(
            "{} — {} ({}) — {}",
            rec.disk_name,
            rec.device_path,
            rec.media_type,
            // Clé française en mémoire (« Succès », « Échec ») : traduite à l'affichage.
            tr(&rec.result_label)
        );
        let cb = CheckButton::with_label(&label);
        cb.add_css_class("disk-checkbox");
        cb.set_active(true);
        list_box.append(&cb);
        checkboxes.push((rec.disk_name.clone(), cb));
    }

    if checkboxes.is_empty() {
        show_error_dialog(
            parent,
            &tr("Certificat PDF"),
            &tr("Aucun disque terminé dans cette session."),
        );
        return;
    }

    let button_row = GtkBox::new(Orientation::Horizontal, 8);
    button_row.set_margin_top(8);
    button_row.set_halign(gtk4::Align::End);
    let cancel_btn = Button::with_label(&tr("Annuler"));
    let generate_btn = Button::with_label(&tr("Générer le PDF"));
    generate_btn.add_css_class("suggested-action");
    button_row.append(&cancel_btn);
    button_row.append(&generate_btn);
    content.append(&button_row);

    dialog.set_default_size(520, 380);
    dialog.set_child(Some(&content));

    let parent_clone = parent.clone();
    let session_clone = session.clone();
    let global_status_clone = global_status.clone();
    let smart_auth_ok_for_generate = smart_auth_ok.clone();
    let dialog_for_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_generate = dialog.clone();
    generate_btn.connect_clicked(move |_| {
        let operator_name = operator_entry.text().to_string();
        if operator_name.trim().is_empty() {
            show_error_dialog(
                &parent_clone,
                &tr("Certificat PDF"),
                &tr("Indiquez le nom de l'opérateur."),
            );
            return;
        }

        let selected: Vec<String> = checkboxes
            .iter()
            .filter(|(_, cb)| cb.is_active())
            .map(|(name, _)| name.clone())
            .collect();
        if selected.is_empty() {
            show_error_dialog(
                &parent_clone,
                &tr("Certificat PDF"),
                &tr("Sélectionnez au moins un disque."),
            );
            return;
        }

        if !authorize_for_action(
            &parent_clone,
            &smart_auth_ok_for_generate,
            &tr("Autorisation requise"),
        ) {
            return;
        }

        dialog_for_generate.close();
        global_status_clone.set_text(&tr("Génération du certificat PDF en cours…"));

        let pdf_mode = if mode_grouped.is_active() {
            certificate::CertificatePdfMode::Grouped
        } else {
            certificate::CertificatePdfMode::PerDisk
        };

        let (tx, rx) = std::sync::mpsc::channel();
        let operator_trimmed = operator_name.trim().to_string();
        let session_for_thread = session_clone.clone();
        // Sans lot sur la clé, le certificat part aussi sur la partition
        // d'export, dans un dossier au nom de la session (avec un lot, il
        // est exporté à la clôture ; sur un poste installé, jamais).
        let no_lot = lot::active_dir().is_none();
        let export_mount = if no_lot {
            lot::export_mount_on_key()
        } else {
            None
        };
        // Sans lot sur un poste : directement dans le dossier de sortie
        // (choisi dans les Réglages, sinon `~/Documents/SecMet-Certificats`).
        let to_output = no_lot && crate::output::applies();
        std::thread::spawn(move || {
            let output = to_output.then(crate::output::resolve);
            let dir = match &output {
                Some(o) => o.dir.clone(),
                None => certificate::certificates_dir(),
            };
            let fallback = output.as_ref().and_then(|o| o.fallback_note());
            let result = certificate::render_pdf_bundle_in(
                &dir,
                &session_for_thread,
                &selected,
                &operator_trimmed,
                pdf_mode,
            )
            .and_then(|exported| {
                // Sur la clé : copie sur l'export, rangée en groupe/,
                // certificats/ (PDF unique avec le numéro de série du
                // portable), preuves/.
                let export = export_mount.map(|mount| {
                    let serial = exported
                        .signed
                        .first()
                        .map(|s| s.payload.bench.serial.as_str());
                    let mut files =
                        vec![lot::Deliverable::session_pdf(exported.pdf.clone(), serial)];
                    files.extend(exported.json.iter().cloned().map(lot::Deliverable::file));
                    files.extend(
                        exported
                            .lot_json
                            .iter()
                            .cloned()
                            .map(lot::Deliverable::file),
                    );
                    lot::copy_to_export(&mount, &session_for_thread.certificate_id, &files)
                });
                // Sur un poste : rangés dans le dossier des certificats.
                let pdf = if to_output {
                    let mut files = vec![exported.pdf.clone()];
                    files.extend(exported.json.iter().cloned());
                    files.extend(exported.lot_json.iter().cloned());
                    lot::arrange_in_place(&dir, &files)?
                        .into_iter()
                        .next()
                        .unwrap_or(exported.pdf)
                } else {
                    exported.pdf
                };
                Ok((pdf, export, fallback))
            });
            let _ = tx.send((result, selected.len(), pdf_mode));
        });

        let parent_for_poll = parent_clone.clone();
        let global_status_for_poll = global_status_clone.clone();
        // Pas d'installation de mise à jour pendant la génération : garde
        // libérée avec le minuteur.
        let pdf_guard = crate::busy::begin(crate::busy::BusyKind::Pdf);
        glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
            let _pdf = &pdf_guard;
            match rx.try_recv() {
                Ok((Ok((path, export, fallback)), disk_count, mode)) => {
                    global_status_for_poll.set_text("");
                    let export_note = export.map(|r| match r {
                        Ok(dir) => trf(
                            "Copié sur la partition d'export : {dir}",
                            &[("dir", &dir.display().to_string())],
                        ),
                        Err(e) => trf(
                            "Copie sur la partition d'export impossible : {error}",
                            &[("error", &e)],
                        ),
                    });
                    let note = match (fallback, export_note) {
                        (Some(a), Some(b)) => Some(format!("{a}\n\n{b}")),
                        (a, b) => a.or(b),
                    };
                    show_pdf_created_dialog(
                        &parent_for_poll,
                        &path,
                        disk_count,
                        mode,
                        note.as_deref(),
                    );
                    glib::ControlFlow::Break
                }
                Ok((Err(e), _, _)) => {
                    global_status_for_poll.set_text("");
                    show_error_dialog(&parent_for_poll, &tr("Échec génération PDF"), &e);
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    global_status_for_poll.set_text("");
                    glib::ControlFlow::Break
                }
            }
        });
    });

    dialog.present();
}

pub(super) fn show_pdf_created_dialog(
    parent: &ApplicationWindow,
    pdf_path: &std::path::Path,
    disk_count: usize,
    mode: certificate::CertificatePdfMode,
    export_note: Option<&str>,
) {
    let args = [
        (
            "disks",
            crate::i18n::count_text(disk_count, "{count} disque", "{count} disques"),
        ),
        ("path", pdf_path.display().to_string()),
        // Les JSON signés vont dans `preuves/`, à côté de `certificats/`
        // (ou à plat dans un ancien dossier sans ce rangement).
        ("proofs", {
            let dir = pdf_path.parent().unwrap_or(std::path::Path::new("."));
            secmet_attest::layout::proofs_dir(&secmet_attest::layout::lot_root(dir))
                .display()
                .to_string()
        }),
    ];
    let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let message = match mode {
        certificate::CertificatePdfMode::Grouped => trf(
            "Certificat PDF groupé créé ({disks} dans le lot).\n\n\
             Fichier :\n{path}\n\n\
             Sa version signée (fichier .json, pour une vérification \
             automatique) est enregistrée dans :\n{proofs}",
            &args,
        ),
        certificate::CertificatePdfMode::PerDisk => trf(
            "Certificat PDF créé ({disks}).\n\n\
             Fichier :\n{path}\n\n\
             La version signée de chaque certificat (fichier .json, pour une \
             vérification automatique) est enregistrée dans :\n{proofs}",
            &args,
        ),
    };
    let message = match export_note {
        Some(note) => format!("{message}\n\n{note}"),
        None => message,
    };
    let dialog = MessageDialog::new(
        Some(parent),
        DialogFlags::MODAL,
        MessageType::Info,
        ButtonsType::None,
        &message,
    );
    apply_color_scheme_class(&dialog);
    dialog.set_title(Some(&tr("Certificat PDF créé")));
    dialog.add_button(&tr("Fermer"), ResponseType::Close);
    dialog.add_button(&tr("Ouvrir le dossier"), ResponseType::Reject);
    dialog.add_button(&tr("Ouvrir le PDF"), ResponseType::Accept);
    dialog.set_default_response(ResponseType::Accept);

    let parent_for_errors = parent.clone();
    let pdf_path_owned = pdf_path.to_path_buf();
    dialog.connect_response(move |d, response| {
        match response {
            ResponseType::Accept => {
                if let Err(e) = certificate::open_pdf(&pdf_path_owned) {
                    show_error_dialog(
                        &parent_for_errors,
                        &tr("Ouverture du PDF"),
                        &trf(
                            "{error}\n\nChemin :\n{path}",
                            &[
                                ("error", &e),
                                ("path", &pdf_path_owned.display().to_string()),
                            ],
                        ),
                    );
                }
            }
            ResponseType::Reject => {
                // Le dossier où le PDF a vraiment été écrit (lot, dossier
                // choisi, ou dossier par défaut après un repli).
                let folder = pdf_path_owned
                    .parent()
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_else(crate::output::display_dir);
                if let Err(e) = certificate::open_folder(&folder) {
                    show_error_dialog(&parent_for_errors, &tr("Ouverture du dossier"), &e);
                }
            }
            _ => {}
        }
        d.close();
    });
    dialog.present();
}

/// Marqueur : l'avis sur le nouvel emplacement des certificats a été vu.
const CERTIFICATES_NOTICE_MARKER: &str = "certificates-location-notice";

/// Une seule fois, sur un poste qui a des certificats d'avant la 0.5.2 dans
/// `~/.secmet_logs/certificates` : dit où vont les nouveaux et où restent
/// les anciens (laissés en place).
pub(super) fn notice_certificates_location(window: &ApplicationWindow) {
    let Some(legacy) = crate::paths::legacy_certificates_dir() else {
        return;
    };
    let marker = crate::paths::config_file(CERTIFICATES_NOTICE_MARKER);
    if marker.exists() {
        return;
    }
    let has_old = std::fs::read_dir(&legacy)
        .map(|entries| {
            entries
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "pdf"))
        })
        .unwrap_or(false);
    if !has_old {
        return;
    }
    if let Some(parent) = marker.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&marker, b"");
    let message = trf(
        "Les certificats sont désormais enregistrés dans :\n{new}\n\n\
         Ceux produits avant cette version restent dans un dossier caché :\n{old}",
        &[
            ("new", &crate::output::display_dir().display().to_string()),
            ("old", &legacy.display().to_string()),
        ],
    );
    let window_for_open = window.clone();
    super::dialogs::confirm_choice(
        window,
        &tr("Nouvel emplacement des certificats"),
        &message,
        (&tr("Ouvrir l'ancien dossier"), &tr("Fermer")),
        move || {
            if let Err(e) = certificate::open_folder(&legacy) {
                show_error_dialog(&window_for_open, &tr("Ouvrir le dossier"), &e);
            }
        },
        || {},
    );
}
