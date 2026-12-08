//! Liste des disques, widgets, sélection globale.
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    ApplicationWindow, Box as GtkBox, Button, CheckButton, Label, Orientation, ProgressBar,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use crate::disk::{detect_disks, DetectedDisks, Disk};
use crate::i18n::{tr, trf};

use super::enrichment::{cancel_enrichment, spawn_disk_enrichment};
use super::types::CondemnContext;
use super::types::{DiskWidget, JobRecord};
use super::verify::attach_verify_details_button;

pub(super) fn create_disk_widget(disk: &Disk) -> DiskWidget {
    let (can_shred, reason) = disk.can_be_shredded();

    // ── Container carte ──────────────────────────────────────────────────────
    let main_container = GtkBox::new(Orientation::Vertical, 6);
    main_container.add_css_class("disk-card");
    main_container.set_margin_bottom(6);

    // ── Ligne 1 : checkbox + nom + badge type + [stop] + badge statut ────────
    let row1 = GtkBox::new(Orientation::Horizontal, 8);
    row1.set_valign(gtk4::Align::Center);

    let checkbox = CheckButton::new();
    checkbox.add_css_class("disk-checkbox");
    checkbox.set_sensitive(can_shred);
    checkbox.set_valign(gtk4::Align::Center);
    row1.append(&checkbox);

    let name_label = Label::new(Some(&disk.name));
    name_label.add_css_class("disk-name");
    name_label.set_xalign(0.0);
    name_label.set_valign(gtk4::Align::Center);
    row1.append(&name_label);

    // Cercle info SMART (info_button) — outline coloré selon l'état
    let info_button = Button::with_label("i");
    info_button.add_css_class("info");
    info_button.add_css_class("info-unknown");
    info_button.set_valign(gtk4::Align::Center);
    info_button.set_cursor_from_name(Some("pointer"));
    row1.append(&info_button);

    // Spacer
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    row1.append(&spacer);

    // Bouton Stop (caché au départ, petit)
    let stop_button = Button::with_label("⏹");
    stop_button.add_css_class("destructive-action");
    stop_button.set_sensitive(false);
    stop_button.set_visible(false);
    stop_button.set_valign(gtk4::Align::Center);
    row1.append(&stop_button);

    // « Marquer à détruire » : disque que l'effacement ne peut pas atteindre
    // (verrou ATA sans mot de passe, lecture seule). Caché sinon.
    let condemn_button = Button::with_label(&tr("Marquer à détruire"));
    condemn_button.add_css_class("condemn-button");
    condemn_button.set_tooltip_text(Some(&tr(
        "Sortir ce disque du circuit de réemploi sans effacement : le certificat et le lot \
         porteront « destruction physique requise ».",
    )));
    condemn_button.set_valign(gtk4::Align::Center);
    condemn_button.set_visible(condemn_offer(disk).is_some());
    row1.append(&condemn_button);

    // « Retirer la zone cachée » : HPA seule sur un port SATA natif. Caché
    // sinon.
    let hpa_button = Button::with_label(&tr("Retirer la zone cachée"));
    hpa_button.set_tooltip_text(Some(&tr(
        "Faire retirer par le système la zone cachée (HPA) de ce disque jusqu'à son prochain \
         arrêt, pour effacer et certifier toute sa capacité.",
    )));
    hpa_button.set_valign(gtk4::Align::Center);
    hpa_button.set_visible(disk.hpa_removable());
    row1.append(&hpa_button);

    // Badge statut — toujours visible
    let status_badge = Button::with_label(&if can_shred {
        tr("INACTIF")
    } else {
        tr("INDISPONIBLE")
    });
    status_badge.add_css_class("status-badge");
    status_badge.add_css_class(if can_shred {
        "status-idle"
    } else {
        "status-failed"
    });
    status_badge.set_sensitive(false);
    status_badge.set_can_focus(false);
    status_badge.set_valign(gtk4::Align::Center);
    row1.append(&status_badge);

    main_container.append(&row1);

    // ── Ligne 2 : sous-titre (type • taille modèle) ─────────────────────────
    let subtitle = disk_subtitle_text(disk, can_shred, &reason);
    let subtitle_label = Label::new(Some(&subtitle));
    subtitle_label.add_css_class("disk-subtitle");
    subtitle_label.set_xalign(0.0);
    subtitle_label.set_margin_start(28);
    main_container.append(&subtitle_label);

    // ── Ligne 3 : barre de progression + texte droit (cachée init) ───────────
    let progress_row = GtkBox::new(Orientation::Horizontal, 8);
    progress_row.set_margin_start(28);
    progress_row.set_visible(false);

    let progress_bar = ProgressBar::new();
    progress_bar.set_show_text(false);
    progress_bar.set_hexpand(true);
    progress_bar.set_valign(gtk4::Align::Center);
    progress_row.append(&progress_bar);

    let progress_text = Label::new(None);
    progress_text.add_css_class("progress-text");
    progress_text.set_xalign(1.0);
    progress_text.set_valign(gtk4::Align::Center);
    // Un libellé long (méthode, ETA) ne doit pas élargir la fenêtre au-delà
    // de l'écran : coupé par des points de suspension au besoin.
    progress_text.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    progress_text.set_max_width_chars(48);
    progress_row.append(&progress_text);

    main_container.append(&progress_row);

    // ── Ligne 4 : vérification (cachée init) ─────────────────────────────────
    let verify_label = Label::new(None);
    verify_label.add_css_class("verify-label");
    verify_label.set_margin_start(28);
    verify_label.set_xalign(0.0);
    verify_label.set_wrap(true);
    verify_label.set_visible(false);
    main_container.append(&verify_label);

    let verify_details_button = Button::with_label(&tr("Détails vérification"));
    verify_details_button.set_margin_start(28);
    verify_details_button.set_halign(gtk4::Align::Start);
    verify_details_button.set_visible(false);
    verify_details_button.set_sensitive(false);
    main_container.append(&verify_details_button);

    // Mise à jour de la bordure de carte selon la sélection
    let container_for_check = main_container.clone();
    checkbox.connect_toggled(move |cb| {
        if cb.is_active() {
            container_for_check.add_css_class("card-selected");
        } else {
            container_for_check.remove_css_class("card-selected");
        }
    });

    DiskWidget {
        disk: disk.clone(),
        checkbox,
        subtitle_label,
        progress_bar,
        progress_text,
        progress_row,
        status_badge,
        verify_label,
        verify_details_button,
        info_button,
        stop_button,
        condemn_button,
        hpa_button,
        container: main_container,
        stop_handler: Rc::new(RefCell::new(None)),
        is_ata_locked: Rc::new(Cell::new(disk.is_locked == Some(true))),
    }
}

/// Explication donnée à l'opérateur pour un disque verrouillé par un mot de
/// passe ATA inconnu (dialogue d'échec et « Marquer à détruire »).
pub(super) fn locked_disk_notice() -> String {
    tr(
        "Ce disque est verrouillé par un mot de passe ATA que SecMet ne contourne jamais. Si vous \
        connaissez le mot de passe du propriétaire, fermez ce dialogue, utilisez le bouton \
        « Déverrouiller » puis relancez l'effacement. Sans ce mot de passe, vous pouvez le sortir \
        du circuit de réemploi : le certificat et le lot porteront « destruction physique \
        requise ».",
    )
}

/// Sortie du circuit de réemploi proposée depuis la liste : code de raison
/// du verdict et explication, pour un disque que l'effacement ne peut pas
/// atteindre. `None` pour tout disque effaçable, système ou monté.
pub(super) fn condemn_offer(disk: &Disk) -> Option<(&'static str, String)> {
    if disk.is_system || disk.is_mounted {
        return None;
    }
    if disk.is_locked == Some(true) {
        return Some(("LockedWithoutPassword", locked_disk_notice()));
    }
    if disk.is_read_only {
        return Some((
            "ReadOnlyMedia",
            tr(
                "Ce disque est en lecture seule : aucune écriture n'est possible et aucun \
                effacement logiciel ne peut aboutir. Vous pouvez le sortir du circuit de \
                réemploi : le certificat et le lot porteront « destruction physique requise ».",
            ),
        ));
    }
    None
}

/// Montre ou cache « Marquer à détruire » et « Retirer la zone cachée »
/// selon l'état courant du disque.
pub(super) fn refresh_condemn_button(widget: &DiskWidget) {
    widget
        .condemn_button
        .set_visible(condemn_offer(&widget.disk).is_some());
    widget.hpa_button.set_visible(widget.disk.hpa_removable());
}

fn attach_condemn_button(ctx: &CondemnContext, disk_widget: &DiskWidget) {
    let disk_name = disk_widget.disk.name.clone();
    {
        let ctx = ctx.clone();
        let disk_name = disk_name.clone();
        disk_widget.condemn_button.connect_clicked(move |_| {
            super::erase::condemn_from_list(&ctx, &disk_name);
        });
    }
    let ctx = ctx.clone();
    disk_widget.hpa_button.connect_clicked(move |_| {
        super::hidden_area_ui::remove_from_list(&ctx, &disk_name);
    });
}

/// Récupère les disques sélectionnés
pub(super) fn get_selected_disks(widgets: &[DiskWidget]) -> Vec<(DiskWidget, Disk)> {
    widgets
        .iter()
        .filter(|w| w.checkbox.is_active())
        .map(|w| (w.clone(), w.disk.clone()))
        .collect()
}

pub(super) fn disk_trace_subtitle(disk: &Disk) -> String {
    let mut text = format!("{} {}", disk.kind.label(), disk_size_text(disk));
    if !disk.model.is_empty() && disk.model != "Unknown" {
        text.push(' ');
        text.push_str(&disk.model);
    }
    text
}

pub(super) fn disk_subtitle_text(disk: &Disk, can_shred: bool, reason: &str) -> String {
    let media_type = disk.kind.label();
    let size = disk_size_text(disk);
    // Parenthèse « modèle - S/N » : le S/N complète le modèle quand il est connu.
    let model_sn = if disk.serial.is_empty() {
        disk.model.clone()
    } else {
        format!("{} - {}", disk.model, disk.serial)
    };
    let mut text = if can_shred {
        format!("{} • {} ({})", media_type, size, model_sn)
    } else {
        format!("{} • {} ({}) — {}", media_type, size, model_sn, reason)
    };
    if disk.is_usb {
        text.push_str(&tr(" — USB (écriture hôte)"));
    }
    if disk.is_locked == Some(true) {
        text.push_str(&tr(" — verrouillé"));
    } else if disk.security_enabled == Some(true) {
        text.push_str(&tr(" — mot de passe ATA actif"));
    }
    if disk.is_frozen == Some(true) {
        text.push_str(&tr(" — gelé"));
    }
    if let Some(recovery) = &disk.recovery {
        text.push_str(&if recovery.recovered() {
            tr(" — mot de passe ATA SecMet levé")
        } else {
            tr(" — mot de passe ATA SecMet non levé")
        });
    }
    text
}

pub(super) fn set_status_badge(badge: &Button, text: &str, css_class: &str) {
    for class in [
        "status-idle",
        "status-pending",
        "status-running",
        "status-done",
        "status-stopped",
        "status-failed",
    ] {
        badge.remove_css_class(class);
    }
    badge.add_css_class(css_class);
    badge.set_label(text);
}

pub(super) fn attach_disk_info_button(window: &ApplicationWindow, disk_widget: &DiskWidget) {
    let window = window.clone();
    let disk_path = disk_widget.disk.path.clone();
    let disk_name = disk_widget.disk.name.clone();
    let locked = disk_widget.is_ata_locked.clone();
    let button = disk_widget.info_button.clone();
    let button_for_click = button.clone();
    button.connect_clicked(move |_| {
        button_for_click.set_sensitive(false);
        crate::disk_info::ui::show_disk_info_window(&window, &disk_name, &disk_path, locked.get());
        button_for_click.set_sensitive(true);
    });
}

pub(super) fn attach_select_all_sync(
    widgets: Rc<RefCell<Vec<DiskWidget>>>,
    select_all: CheckButton,
    updating: Rc<Cell<bool>>,
    selected_total_label: Label,
) {
    for widget in widgets.borrow().iter() {
        let widgets = widgets.clone();
        let select_all = select_all.clone();
        let updating = updating.clone();
        let selected_total_label = selected_total_label.clone();
        widget.checkbox.connect_toggled(move |_| {
            update_select_all_state(
                &widgets.borrow(),
                &select_all,
                updating.as_ref(),
                &selected_total_label,
            );
        });
    }

    update_select_all_state(
        &widgets.borrow(),
        &select_all,
        updating.as_ref(),
        &selected_total_label,
    );
}

pub(super) fn update_select_all_state(
    widgets: &[DiskWidget],
    select_all: &CheckButton,
    updating: &Cell<bool>,
    selected_total_label: &Label,
) {
    let selectable: Vec<&DiskWidget> = widgets
        .iter()
        .filter(|w| w.checkbox.is_sensitive())
        .collect();

    updating.set(true);
    select_all
        .set_active(!selectable.is_empty() && selectable.iter().all(|w| w.checkbox.is_active()));
    updating.set(false);
    select_all.set_sensitive(!selectable.is_empty());

    // Total des disques cochés et encore sélectionnables : un disque traité
    // (grisé) ne compte plus.
    let selected_bytes = selectable
        .iter()
        .filter(|w| w.checkbox.is_active())
        .map(|w| disk_bytes(&w.disk).unwrap_or(0))
        .sum::<u64>();
    selected_total_label.set_text(&trf(
        "Total sélectionné : {size}",
        &[("size", &capacity_text(selected_bytes))],
    ));
    refresh_action_buttons(widgets);
}

/// Taille en octets : celle de l'inventaire, sinon déduite du libellé lsblk.
fn disk_bytes(disk: &Disk) -> Option<u64> {
    if disk.size_bytes > 0 {
        Some(disk.size_bytes)
    } else {
        parse_size_to_bytes(&disk.size)
    }
}

/// Taille d'un disque pour l'écran, dans la même unité que le total
/// sélectionné (Go décimaux) ; libellé lsblk brut si la taille est inconnue.
pub(super) fn disk_size_text(disk: &Disk) -> String {
    match disk_bytes(disk) {
        Some(bytes) if bytes > 0 => capacity_text(bytes),
        _ => disk.size.clone(),
    }
}

/// Capacité en unités décimales (Mo, Go, To), comme les fabricants : une
/// décimale sous 100, aucune au-delà ; « 0 Go » pour rien.
pub(super) fn capacity_text(bytes: u64) -> String {
    if bytes == 0 {
        return trf("{n} Go", &[("n", "0")]);
    }
    let b = bytes as f64;
    let (value, key) = if b >= 1e12 {
        (b / 1e12, "{n} To")
    } else if b >= 1e9 {
        (b / 1e9, "{n} Go")
    } else {
        (b / 1e6, "{n} Mo")
    };
    let mut n = if value < 100.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    };
    if let Some(stripped) = n.strip_suffix(".0") {
        n = stripped.to_string();
    }
    if crate::i18n::current() != crate::i18n::Lang::En {
        n = n.replace('.', ",");
    }
    trf(key, &[("n", &n)])
}

/// Boutons d'action dont l'état dépend de la liste des disques.
pub(super) struct ActionButtons {
    pub start: Button,
    pub unlock: Button,
    pub defrozen: Button,
    pub operations_active: Rc<Cell<bool>>,
}

thread_local! {
    static ACTION_BUTTONS: RefCell<Option<ActionButtons>> = const { RefCell::new(None) };
}

pub(super) fn register_action_buttons(buttons: ActionButtons) {
    ACTION_BUTTONS.with(|b| *b.borrow_mut() = Some(buttons));
}

/// Actifs seulement quand ils ont un objet : Lancer avec un disque coché,
/// Déverrouiller avec un mot de passe ATA rapporté, Dégeler avec un disque
/// gelé ; tous inactifs pendant un effacement.
pub(super) fn refresh_action_buttons(widgets: &[DiskWidget]) {
    ACTION_BUTTONS.with(|b| {
        let Some(b) = b.borrow().as_ref().map(|b| {
            (
                b.start.clone(),
                b.unlock.clone(),
                b.defrozen.clone(),
                b.operations_active.get(),
            )
        }) else {
            return;
        };
        let (start, unlock, defrozen, busy) = b;
        start.set_sensitive(
            !busy
                && widgets
                    .iter()
                    .any(|w| w.checkbox.is_sensitive() && w.checkbox.is_active()),
        );
        unlock.set_sensitive(!busy && widgets.iter().any(|w| w.disk.has_ata_password()));
        defrozen.set_sensitive(!busy && widgets.iter().any(|w| w.disk.is_frozen == Some(true)));
    });
}

/// Issue d'un chargement de la liste.
pub(super) enum LoadOutcome {
    /// Liste rendue (éventuellement vide) ; `root_traced` : voir
    /// [`crate::disk::Disk::root_traced`].
    Loaded { root_traced: Option<bool> },
    /// Session ouverte mais inventaire impossible ; l'erreur est affichée
    /// dans la liste.
    InventoryFailed(String),
    /// Session administrateur refusée ou impossible.
    AuthFailed(String),
}

thread_local! {
    static LOAD_GENERATION: Cell<u64> = const { Cell::new(0) };
}

fn clear_list(disk_list_box: &GtkBox) {
    while let Some(child) = disk_list_box.first_child() {
        disk_list_box.remove(&child);
    }
}

/// Message centré dans la liste vide, avec un indicateur d'activité si `busy`.
fn show_list_notice(disk_list_box: &GtkBox, text: &str, busy: bool) {
    let row = GtkBox::new(Orientation::Horizontal, 8);
    row.set_halign(gtk4::Align::Center);
    row.set_margin_top(24);
    if busy {
        let spinner = gtk4::Spinner::new();
        spinner.start();
        row.append(&spinner);
    }
    let label = Label::new(Some(text));
    label.set_wrap(true);
    if !busy {
        label.add_css_class("empty-state-error");
    }
    row.append(&label);
    disk_list_box.append(&row);
}

/// Vide la liste puis la recharge sans bloquer l'interface : l'ouverture de
/// la session administrateur (invite Polkit, jusqu'à plusieurs minutes) et
/// l'inventaire tournent sur un fil dédié pendant que la fenêtre reste
/// réactive ; `on_done` reçoit l'issue une fois la liste rendue. Un
/// chargement relancé entre-temps rend le précédent caduc : son résultat est
/// ignoré et son `on_done` n'est pas appelé.
#[allow(clippy::too_many_arguments)]
pub(super) fn load_disks_into_list(
    disk_list_box: &GtkBox,
    disk_widgets: &Rc<RefCell<Vec<DiskWidget>>>,
    window: &ApplicationWindow,
    job_states: &Rc<RefCell<HashMap<String, JobRecord>>>,
    smart_auth_ok: &Rc<Cell<bool>>,
    select_all_button: &CheckButton,
    select_all_updating: &Rc<Cell<bool>>,
    selected_total_label: &Label,
    operations_active: &Rc<Cell<bool>>,
    condemn: &CondemnContext,
    on_done: Box<dyn FnOnce(LoadOutcome)>,
) {
    cancel_enrichment();
    clear_list(disk_list_box);
    disk_widgets.borrow_mut().clear();
    job_states.borrow_mut().clear();
    select_all_updating.set(true);
    select_all_button.set_active(false);
    select_all_updating.set(false);
    select_all_button.set_sensitive(false);
    selected_total_label.set_text(&tr("Total sélectionné : 0 Go"));
    let notice = if crate::helper_client::is_active() {
        tr("Inventaire des disques en cours…")
    } else {
        tr("Authentification administrateur en cours…")
    };
    show_list_notice(disk_list_box, &notice, true);

    let generation = LOAD_GENERATION.with(|g| {
        g.set(g.get().wrapping_add(1));
        g.get()
    });
    let (tx, rx) = mpsc::channel::<Result<DetectedDisks, LoadOutcome>>();
    std::thread::spawn(move || {
        let result = match crate::helper_client::ensure() {
            Err(e) => Err(LoadOutcome::AuthFailed(e)),
            Ok(_) => detect_disks().map_err(LoadOutcome::InventoryFailed),
        };
        let _ = tx.send(result);
    });

    let disk_list_box = disk_list_box.clone();
    let disk_widgets = disk_widgets.clone();
    let window = window.clone();
    let job_states = job_states.clone();
    let smart_auth_ok = smart_auth_ok.clone();
    let select_all_button = select_all_button.clone();
    let select_all_updating = select_all_updating.clone();
    let selected_total_label = selected_total_label.clone();
    let operations_active = operations_active.clone();
    let condemn = condemn.clone();
    let mut on_done = Some(on_done);
    // Chargement en cours tant que le minuteur vit : pas d'installation de
    // mise à jour pendant ce temps.
    let busy = crate::busy::begin(crate::busy::BusyKind::Inventory);
    glib::timeout_add_local(Duration::from_millis(100), move || {
        let _busy = &busy;
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => Err(LoadOutcome::AuthFailed(tr(
                "Le composant système n'a pas répondu.",
            ))),
        };
        if LOAD_GENERATION.with(|g| g.get()) != generation {
            return glib::ControlFlow::Break;
        }
        let outcome = render_disks(
            &disk_list_box,
            &disk_widgets,
            &window,
            &job_states,
            &smart_auth_ok,
            &select_all_button,
            &select_all_updating,
            &selected_total_label,
            &operations_active,
            &condemn,
            result,
        );
        if let Some(done) = on_done.take() {
            done(outcome);
        }
        glib::ControlFlow::Break
    });
}

/// Rend le résultat d'un chargement : cartes, enrichissement, ou message
/// d'erreur dans la liste.
#[allow(clippy::too_many_arguments)]
fn render_disks(
    disk_list_box: &GtkBox,
    disk_widgets: &Rc<RefCell<Vec<DiskWidget>>>,
    window: &ApplicationWindow,
    job_states: &Rc<RefCell<HashMap<String, JobRecord>>>,
    smart_auth_ok: &Rc<Cell<bool>>,
    select_all_button: &CheckButton,
    select_all_updating: &Rc<Cell<bool>>,
    selected_total_label: &Label,
    operations_active: &Rc<Cell<bool>>,
    condemn: &CondemnContext,
    result: Result<DetectedDisks, LoadOutcome>,
) -> LoadOutcome {
    clear_list(disk_list_box);
    let DetectedDisks { disks, root_traced } = match result {
        Ok(detected) => detected,
        Err(outcome) => {
            let text = match &outcome {
                LoadOutcome::AuthFailed(e) => {
                    eprintln!("❌ Session administrateur: {e}");
                    trf(
                        "❌ Session administrateur impossible : {error}",
                        &[("error", e.as_str())],
                    )
                }
                LoadOutcome::InventoryFailed(e) => {
                    eprintln!("❌ Inventaire disques: {e}");
                    trf(
                        "❌ Inventaire impossible : {error}",
                        &[("error", e.as_str())],
                    )
                }
                LoadOutcome::Loaded { .. } => String::new(),
            };
            show_list_notice(disk_list_box, &text, false);
            select_all_button.set_sensitive(false);
            selected_total_label.set_text(&tr("Total sélectionné : 0 Go"));
            refresh_action_buttons(&disk_widgets.borrow());
            smart_auth_ok.set(false);
            return outcome;
        }
    };
    smart_auth_ok.set(true);
    if disks.is_empty() {
        let no_disk_label = Label::new(Some(&tr("❌ Aucun disque détecté")));
        no_disk_label.add_css_class("empty-state-error");
        disk_list_box.append(&no_disk_label);
        select_all_button.set_sensitive(false);
        select_all_button.set_active(false);
        selected_total_label.set_text(&tr("Total sélectionné : 0 Go"));
        refresh_action_buttons(&disk_widgets.borrow());
        smart_auth_ok.set(crate::helper_client::is_active());
    } else {
        for disk in disks {
            let disk_widget = create_disk_widget(&disk);
            attach_disk_info_button(window, &disk_widget);
            attach_verify_details_button(window, job_states, &disk_widget);
            attach_condemn_button(condemn, &disk_widget);
            disk_list_box.append(&disk_widget.container);
            disk_widgets.borrow_mut().push(disk_widget);
        }
        spawn_disk_enrichment(
            disk_widgets.clone(),
            smart_auth_ok.clone(),
            select_all_button.clone(),
            select_all_updating.clone(),
            selected_total_label.clone(),
            operations_active.clone(),
        )
        .unwrap_or_else(|e| {
            eprintln!("❌ Enrichissement disques: {e}");
            smart_auth_ok.set(false);
        });
        select_all_button.set_sensitive(true);
        attach_select_all_sync(
            disk_widgets.clone(),
            select_all_button.clone(),
            select_all_updating.clone(),
            selected_total_label.clone(),
        );
    }
    LoadOutcome::Loaded { root_traced }
}

/// Avis sur l'hôte sous la bannière : visible seulement quand la racine n'a
/// pas pu être rattachée à un disque local (média live, ZFS), cas où le
/// disque système n'est protégé que par le verrou exclusif du noyau.
pub(super) fn update_host_notice(label: &Label, root_traced: Option<bool>) {
    // Mode clé live (annexe M, §M.8) : l'avis est attendu, le bandeau de lot
    // le remplace.
    if root_traced == Some(false) && !super::lot_ui::enabled() {
        label.set_text(&tr(
            "⚠ Disque système non identifié : la racine n'a pas pu être rattachée à un disque \
             local (média live ou ZFS). Le disque système n'est protégé que par le verrou \
             exclusif du noyau : vérifiez la sélection avant de lancer un effacement.",
        ));
        label.set_visible(true);
    } else {
        label.set_visible(false);
    }
}

pub(super) fn parse_size_to_bytes(size: &str) -> Option<u64> {
    let normalized = size.trim().replace(',', ".");
    if normalized.is_empty() {
        return None;
    }

    let mut number = String::new();
    let mut unit = String::new();

    for ch in normalized.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            number.push(ch);
        } else if !ch.is_whitespace() {
            unit.push(ch);
        }
    }

    let value = number.parse::<f64>().ok()?;
    let unit = unit.to_uppercase();

    let multiplier = match unit.as_str() {
        "" | "B" => 1_f64,
        "K" | "KB" => 1_000_f64,
        "M" | "MB" => 1_000_000_f64,
        "G" | "GB" => 1_000_000_000_f64,
        "T" | "TB" => 1_000_000_000_000_f64,
        "P" | "PB" => 1_000_000_000_000_000_f64,
        "KI" | "KIB" => 1_024_f64,
        "MI" | "MIB" => 1_024_f64.powi(2),
        "GI" | "GIB" => 1_024_f64.powi(3),
        "TI" | "TIB" => 1_024_f64.powi(4),
        "PI" | "PIB" => 1_024_f64.powi(5),
        _ => return None,
    };

    Some((value * multiplier) as u64)
}

#[cfg(test)]
mod tests {
    use super::capacity_text;

    #[test]
    fn capacities_use_one_decimal_unit_system() {
        crate::i18n::set_current(crate::i18n::Lang::Fr);
        // 20 Gio (lsblk « 20G ») : même valeur que le total sélectionné.
        assert_eq!(capacity_text(21_474_836_480), "21,5 Go");
        assert_eq!(capacity_text(500_107_862_016), "500 Go");
        assert_eq!(capacity_text(2_000_398_934_016), "2 To");
        assert_eq!(capacity_text(31_037_440), "31 Mo");
        assert_eq!(capacity_text(0), "0 Go");
    }
}
