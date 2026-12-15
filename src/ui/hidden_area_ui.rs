//! Zone cachée (HPA) retirée au lancement de l'effacement : avant que la
//! session de certificats et l'entrée du lot ne soient ouvertes, le noyau
//! retire la HPA de chaque disque sélectionné qui en porte une seule (sans
//! DCO) sur un port SATA natif (helper, `RemoveHiddenArea`), un disque à la
//! fois et avant qu'aucun effacement ne tourne. Le disque revenu est relu
//! (même numéro de série) ; il est ensuite effacé et certifié en entier.
//!
//! Un retrait qui échoue (HPA verrouillée par le BIOS, disque revenu sous un
//! autre nom, port non SATA) laisse le disque intact : il n'est pas effacé et
//! passe « à relancer » avec la raison, les autres disques partent.

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::Arc;

use glib::ControlFlow;
use gtk4::Label;

use crate::disk::Disk;
use crate::helper_client::{self, Helper, HiddenAreaOutcome, ScanResult};
use crate::i18n::{tr, trf};

/// Zone cachée retirée : inspection du disque revenu et capacités (secteurs)
/// avant et après le retrait.
#[derive(Debug)]
pub(super) struct Removed {
    pub(super) scan: Box<ScanResult>,
    pub(super) sectors_before: u64,
    pub(super) sectors_after: u64,
}

/// Appels au helper dont le retrait a besoin (doublure dans les tests).
pub(super) trait HiddenAreaApi {
    fn scan(&self, name: &str) -> Result<ScanResult, String>;
    fn remove(&self, token: &str) -> Result<HiddenAreaOutcome, String>;
}

struct HelperApi(Arc<Helper>);

impl HiddenAreaApi for HelperApi {
    fn scan(&self, name: &str) -> Result<ScanResult, String> {
        helper_client::scan_device(&self.0, name, helper_client::default_preferences())
            .map_err(String::from)
    }

    fn remove(&self, token: &str) -> Result<HiddenAreaOutcome, String> {
        helper_client::remove_hidden_area(&self.0, token).map_err(String::from)
    }
}

/// Retire la zone cachée de `expected`, le disque confirmé par l'opérateur.
/// `Err` : message pour l'opérateur ; le disque n'a pas été effacé.
pub(super) fn remove_one(api: &impl HiddenAreaApi, expected: &Disk) -> Result<Removed, String> {
    let name = expected.name.as_str();
    let serial = expected.serial.trim();
    // Sans numéro de série, rien ne prouverait que le disque revenu sur le
    // port est celui qui a été confirmé.
    if serial.is_empty() {
        return Err(trf(
            "La zone cachée de {disk} n'a pas été retirée : le disque n'expose pas de numéro de série, SecMet ne pourrait pas vérifier qu'il revient identique. Rien n'a été effacé. Démarrez le poste sur la clé SecMet (la zone cachée y est retirée au démarrage), puis relancez.",
            &[("disk", name)],
        ));
    }
    let scan = api.scan(name)?;
    if !expected.same_disk_as(&scan) {
        return Err(super::erase::disk_changed_message(name, expected, &scan));
    }
    let done = api.remove(&scan.token).map_err(|e| {
        trf(
            "La zone cachée de {disk} n'a pas pu être retirée : {error}\n\nRien n'a été effacé. Démarrez le poste sur la clé SecMet ou branchez le disque sur un port SATA d'un autre poste, puis relancez.",
            &[("disk", name), ("error", &e)],
        )
    })?;
    if done.name != name {
        return Err(trf(
            "La zone cachée de {disk} a été retirée, mais le disque est revenu sous le nom {back}. Rien n'a été effacé. Rafraîchissez la liste, vérifiez le disque puis relancez.",
            &[("disk", name), ("back", &done.name)],
        ));
    }
    if done.hpa_remaining > 0 {
        return Err(trf(
            "La zone cachée de {disk} n'a pas pu être retirée : le BIOS du poste la verrouille. Rien n'a été effacé. Démarrez le poste sur la clé SecMet ou branchez le disque sur un autre poste, puis relancez.",
            &[("disk", name)],
        ));
    }
    let back = api.scan(name).map_err(|e| {
        trf(
            "La zone cachée de {disk} a été retirée, mais le disque n'a pas pu être relu : {error}. Rien n'a été effacé. Rafraîchissez la liste puis relancez.",
            &[("disk", name), ("error", &e)],
        )
    })?;
    if back.identity.serial.trim() != serial {
        return Err(super::erase::disk_changed_message(name, expected, &back));
    }
    Ok(Removed {
        scan: Box::new(back),
        sectors_before: done.sectors_before,
        sectors_after: done.sectors_after,
    })
}

enum Message {
    Working(String),
    Finished(String, Result<Removed, String>),
}

/// Retire, hors du fil GTK et un disque à la fois, la zone cachée de chaque
/// disque de `disks`, puis appelle `done` avec le résultat par nom de disque.
pub(super) fn remove_before_erase(
    disks: Vec<Disk>,
    status: Label,
    done: impl FnOnce(HashMap<String, Result<Removed, String>>) + 'static,
) {
    let (tx, rx) = mpsc::channel::<Message>();
    std::thread::spawn(move || {
        for disk in disks {
            let _ = tx.send(Message::Working(disk.name.clone()));
            let outcome = match helper_client::current() {
                Some(helper) => remove_one(&HelperApi(helper), &disk),
                None => Err(tr("Session administrateur absente")),
            };
            let _ = tx.send(Message::Finished(disk.name.clone(), outcome));
        }
    });
    let mut results = HashMap::new();
    let mut done = Some(done);
    glib::timeout_add_local(std::time::Duration::from_millis(200), move || loop {
        match rx.try_recv() {
            Ok(Message::Working(name)) => status.set_text(&trf(
                "Retrait de la zone cachée de {disk}…",
                &[("disk", &name)],
            )),
            Ok(Message::Finished(name, outcome)) => {
                results.insert(name, outcome);
            }
            Err(mpsc::TryRecvError::Empty) => return ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                status.set_text("");
                if let Some(done) = done.take() {
                    done(std::mem::take(&mut results));
                }
                return ControlFlow::Break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::cell::RefCell;

    fn scan(serial: &str, fingerprint: &str, size: u64, token: &str) -> ScanResult {
        serde_json::from_value(serde_json::json!({
            "token": token,
            "identity": {"name": "sdb", "major": 8, "minor": 16, "serial": serial, "fingerprint": fingerprint},
            "disk": {"name": "sdb", "serial": serial, "size_bytes": size, "size_label": format!("{size} B")},
            "verdict": {"state": "ready", "reasons": []}
        }))
        .unwrap()
    }

    /// Disque `sdb` (série SN) confirmé avec sa HPA : 118,2 Gio visibles.
    fn confirmed() -> Disk {
        let mut disk = Disk::from_inventory(
            &serde_json::from_value(serde_json::json!({
                "name": "sdb", "path": "/dev/sdb", "size_bytes": 126_961_934_336u64,
                "size_label": "118.2G", "transport": "sata", "serial": "SN"
            }))
            .unwrap(),
        );
        disk.apply_scan(&scan("SN", "fp-hpa", 126_961_934_336, "t0"));
        disk
    }

    struct Fake {
        scans: RefCell<Vec<Result<ScanResult, String>>>,
        removal: Result<HiddenAreaOutcome, String>,
        removed_with: RefCell<Vec<String>>,
    }

    impl Fake {
        fn new(
            scans: Vec<Result<ScanResult, String>>,
            removal: Result<HiddenAreaOutcome, String>,
        ) -> Self {
            Self {
                scans: RefCell::new(scans.into_iter().rev().collect()),
                removal,
                removed_with: RefCell::new(Vec::new()),
            }
        }
    }

    impl HiddenAreaApi for Fake {
        fn scan(&self, _name: &str) -> Result<ScanResult, String> {
            self.scans.borrow_mut().pop().unwrap()
        }
        fn remove(&self, token: &str) -> Result<HiddenAreaOutcome, String> {
            self.removed_with.borrow_mut().push(token.to_string());
            self.removal.clone()
        }
    }

    fn outcome(name: &str, remaining: u64) -> HiddenAreaOutcome {
        HiddenAreaOutcome {
            name: name.into(),
            sectors_before: 247_972_528,
            sectors_after: 250_069_680 - remaining,
            hpa_remaining: remaining,
        }
    }

    #[test]
    fn the_disk_comes_back_whole_and_is_rescanned() {
        let api = Fake::new(
            vec![
                Ok(scan("SN", "fp-hpa", 126_961_934_336, "t1")),
                Ok(scan("SN", "fp-full", 128_035_676_160, "t2")),
            ],
            Ok(outcome("sdb", 0)),
        );
        let removed = remove_one(&api, &confirmed()).unwrap();
        assert_eq!(*api.removed_with.borrow(), ["t1"]);
        assert_eq!(removed.sectors_before, 247_972_528);
        assert_eq!(removed.sectors_after, 250_069_680);
        assert_eq!(removed.scan.disk.size_bytes, 128_035_676_160);
        // Le disque mis à jour est celui que le lancement relira.
        let mut disk = confirmed();
        disk.apply_scan(&removed.scan);
        assert!(disk.same_disk_as(&scan("SN", "fp-full", 128_035_676_160, "t3")));
    }

    #[test]
    fn a_bios_locked_area_stops_the_disk_before_any_erase() {
        let api = Fake::new(
            vec![Ok(scan("SN", "fp-hpa", 126_961_934_336, "t1"))],
            Ok(outcome("sdb", 2_097_152)),
        );
        let e = remove_one(&api, &confirmed()).unwrap_err();
        assert!(e.contains("BIOS"), "{e}");
        assert!(e.contains("Rien n'a été effacé"), "{e}");
    }

    #[test]
    fn a_disk_back_under_another_name_asks_for_a_refresh() {
        let api = Fake::new(
            vec![Ok(scan("SN", "fp-hpa", 126_961_934_336, "t1"))],
            Ok(outcome("sdc", 0)),
        );
        let e = remove_one(&api, &confirmed()).unwrap_err();
        assert!(e.contains("sdc") && e.contains("Rafraîchissez"), "{e}");
    }

    #[test]
    fn a_swapped_disk_is_never_touched() {
        let api = Fake::new(
            vec![Ok(scan("OTHER", "fp-other", 126_961_934_336, "t1"))],
            Ok(outcome("sdb", 0)),
        );
        let e = remove_one(&api, &confirmed()).unwrap_err();
        assert!(e.contains("a changé"), "{e}");
        assert!(api.removed_with.borrow().is_empty());
    }

    #[test]
    fn another_disk_back_on_the_port_is_refused() {
        let api = Fake::new(
            vec![
                Ok(scan("SN", "fp-hpa", 126_961_934_336, "t1")),
                Ok(scan("OTHER", "fp-other", 128_035_676_160, "t2")),
            ],
            Ok(outcome("sdb", 0)),
        );
        let e = remove_one(&api, &confirmed()).unwrap_err();
        assert!(e.contains("a changé"), "{e}");
    }

    #[test]
    fn a_disk_without_serial_is_left_alone() {
        let mut disk = confirmed();
        disk.serial.clear();
        let api = Fake::new(Vec::new(), Ok(outcome("sdb", 0)));
        let e = remove_one(&api, &disk).unwrap_err();
        assert!(e.contains("numéro de série"), "{e}");
        assert!(api.removed_with.borrow().is_empty());
    }

    #[test]
    fn a_helper_refusal_is_reported_with_the_way_out() {
        let api = Fake::new(
            vec![Ok(scan("SN", "fp-hpa", 126_961_934_336, "t1"))],
            Err("disque hors d'un port SATA natif".into()),
        );
        let e = remove_one(&api, &confirmed()).unwrap_err();
        assert!(
            e.contains("port SATA natif") && e.contains("clé SecMet"),
            "{e}"
        );
    }
}
