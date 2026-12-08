//! « Retirer la zone cachée » : le noyau retire la HPA d'un disque SATA
//! jusqu'à son prochain arrêt (helper, `RemoveHiddenArea`), puis la liste
//! est rafraîchie : le disque y revient vu en entier, effaçable et
//! certifiable.

use glib::ControlFlow;
use gtk4::prelude::*;
use gtk4::{ButtonsType, DialogFlags, MessageDialog, MessageType};

use crate::helper_client;
use crate::i18n::{tr, trf};

use super::dialogs::{confirm_action, show_error_dialog};
use super::types::CondemnContext;

fn show_info(ctx: &CondemnContext, title: &str, message: &str) {
    let dialog = MessageDialog::new(
        Some(&ctx.window),
        DialogFlags::MODAL,
        MessageType::Info,
        ButtonsType::Ok,
        message,
    );
    dialog.set_title(Some(title));
    dialog.connect_response(|d, _| d.destroy());
    dialog.present();
}

pub(super) fn remove_from_list(ctx: &CondemnContext, disk_name: &str) {
    if ctx.operations_active.get() {
        show_error_dialog(
            &ctx.window,
            &tr("Opération en cours"),
            &tr("Terminez ou attendez la fin des effacements avant de retirer une zone cachée."),
        );
        return;
    }
    let title = trf("Retirer la zone cachée de {disk} ?", &[("disk", disk_name)]);
    let message = tr(
        "Le constructeur a masqué la fin de ce disque (zone cachée HPA, souvent une partition de \
         récupération) : sans la retirer, SecMet ne peut ni l'effacer ni certifier le disque.\n\n\
         Le système la retire jusqu'au prochain arrêt du disque : rien n'est écrit sur le disque, \
         il est déconnecté puis reconnecté quelques secondes, puis la liste est rafraîchie. Le \
         disque pourra alors être effacé en entier, zone cachée comprise.\n\nContinuer ?",
    );
    let ctx = ctx.clone();
    let name = disk_name.to_string();
    confirm_action(&ctx.window.clone(), &title, &message, move || {
        run(ctx, name);
    });
}

fn run(ctx: CondemnContext, name: String) {
    ctx.operations_active.set(true);
    ctx.refresh_button.set_sensitive(false);
    super::disk_list::refresh_action_buttons(&ctx.disk_widgets.borrow());
    ctx.global_status.set_text(&trf(
        "Retrait de la zone cachée de {disk}…",
        &[("disk", &name)],
    ));
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let name = name.clone();
        std::thread::spawn(move || {
            let outcome = helper_client::current()
                .ok_or_else(|| tr("Session administrateur absente"))
                .and_then(|h| {
                    let scan =
                        helper_client::scan_device(&h, &name, helper_client::default_preferences())
                            .map_err(String::from)?;
                    helper_client::remove_hidden_area(&h, &scan.token).map_err(String::from)
                });
            let _ = tx.send(outcome);
        });
    }
    let busy = crate::busy::begin(crate::busy::BusyKind::Smart);
    glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
        let _busy = &busy;
        let outcome = match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(std::sync::mpsc::TryRecvError::Empty) => return ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(tr("Le composant système n'a pas répondu."))
            }
        };
        ctx.operations_active.set(false);
        ctx.refresh_button.set_sensitive(true);
        super::disk_list::refresh_action_buttons(&ctx.disk_widgets.borrow());
        ctx.global_status.set_text("");
        match outcome {
            Ok(done) if done.hpa_remaining > 0 => show_error_dialog(
                &ctx.window,
                &tr("Zone cachée toujours présente"),
                &trf(
                    "La zone cachée de {disk} n'a pas pu être retirée : le BIOS du poste la \
                     verrouille. Branchez le disque sur un autre poste (ou démarrez celui-ci sur \
                     la clé SecMet) ; sinon le disque ne peut pas être certifié.",
                    &[("disk", &done.name)],
                ),
            ),
            Ok(done) => show_info(
                &ctx,
                &tr("Zone cachée retirée"),
                &trf(
                    "Zone cachée retirée jusqu'au prochain arrêt du disque : {disk} est vu en \
                     entier ({after} secteurs au lieu de {before}). La liste est rafraîchie ; \
                     lancez l'effacement sans éteindre ni débrancher le disque.",
                    &[
                        ("disk", &done.name),
                        ("after", &done.sectors_after.to_string()),
                        ("before", &done.sectors_before.to_string()),
                    ],
                ),
            ),
            Err(e) => show_error_dialog(&ctx.window, &tr("Zone cachée"), &e),
        }
        // Nouveau numéro de périphérique, nouvelle capacité : l'inventaire
        // est refait dans tous les cas.
        ctx.refresh_button.emit_clicked();
        ControlFlow::Break
    });
}
