//! Disques candidats et règles d'admissibilité : seuls les disques
//! amovibles assez grands, sans partition système montée, sont proposés.

use crate::platform;

/// Taille minimale d'une clé : l'image fait 11 Gio, la partition d'export
/// s'agrandit ensuite jusqu'au bout.
pub const MIN_SIZE: u64 = 12_000_000_000;

/// Un disque entier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// Chemin système (`/dev/sdb`, `\\.\PhysicalDrive2`).
    pub path: String,
    /// Constructeur et modèle.
    pub name: String,
    /// Numéro de série, s'il est connu.
    pub serial: Option<String>,
    /// Taille en octets.
    pub size: u64,
    /// Amovible : USB, carte SD, média amovible ; pas le bit « branchable à
    /// chaud » des ports SATA internes.
    pub removable: bool,
    /// Bus (`usb`, `sata`, `nvme`…).
    pub transport: Option<String>,
    /// Points de montage de ses partitions.
    pub mounted: Vec<String>,
}

impl Disk {
    /// Même disque physique que `seen` (relevé au moment du choix) : même
    /// chemin, même numéro de série, même taille, même modèle. Un autre
    /// disque qui prend le chemin d'une clé retirée (`/dev/sdb` réattribué)
    /// n'est pas le disque que l'opérateur a choisi et vérifié.
    pub fn same_device(&self, seen: &Disk) -> bool {
        self.path == seen.path
            && self.serial == seen.serial
            && self.size == seen.size
            && self.name == seen.name
    }

    /// Raison pour laquelle le disque ne peut pas recevoir l'image, sinon
    /// `None`.
    pub fn refusal(&self, needed: u64) -> Option<String> {
        if !self.removable {
            return Some("disque interne".to_string());
        }
        if self.has_system_mount() {
            return Some("porte le système en cours".to_string());
        }
        if self.size < needed.max(MIN_SIZE) {
            return Some(format!(
                "trop petit ({} ; {} requis)",
                crate::fmt_size_decimal(self.size),
                crate::fmt_size_decimal(needed.max(MIN_SIZE))
            ));
        }
        None
    }

    fn has_system_mount(&self) -> bool {
        self.mounted.iter().any(|m| is_system_mount(m))
    }

    /// Ligne de description pour `--list-disks` et le journal.
    pub fn describe(&self) -> String {
        format!(
            "{}  {}  {}  série {}  {}{}",
            self.path,
            self.name,
            crate::fmt_size_decimal(self.size),
            self.serial.as_deref().unwrap_or("?"),
            self.transport.as_deref().unwrap_or("?"),
            if self.mounted.is_empty() {
                String::new()
            } else {
                format!("  monté : {}", self.mounted.join(", "))
            }
        )
    }
}

/// Point de montage du système en cours ou de la clé SecMet démarrée : un
/// disque qui en porte un n'est jamais une cible.
pub fn is_system_mount(m: &str) -> bool {
    let system_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_string())
        .to_uppercase();
    m == "/"
        // Support de la clé SecMet démarrée (live) et ses partitions :
        // jamais une cible (audit de sécurité du 2026-12-07, L12).
        || m.starts_with("/run/live/")
        || m.starts_with("/lib/live/mount/")
        || m.starts_with("/usr/lib/live/mount/")
        || m == "/cdrom"
        || m == "/media/secmet-data"
        || m == "/media/secmet-export"
        || m == "/home"
        || m == "/usr"
        || m == "/var"
        || m.starts_with("/boot")
        || m == "[SWAP]"
        || m.starts_with("C:")
        || m.to_uppercase().starts_with(&system_drive)
}

/// Tous les disques entiers, triés par chemin ; le filtrage est laissé à
/// l'interface pour expliquer chaque refus.
pub fn list() -> Result<Vec<Disk>, String> {
    let mut d = platform::list_disks()?;
    d.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(size: u64) -> Disk {
        Disk {
            path: "/dev/sdb".into(),
            name: "SanDisk Ultra".into(),
            serial: None,
            size,
            removable: true,
            transport: Some("usb".into()),
            mounted: vec![],
        }
    }

    #[test]
    fn another_disk_under_the_same_path_is_not_the_chosen_one() {
        let mut key = usb(16_000_000_000);
        key.serial = Some("KEY-1".into());
        // Rafraîchissement : la même clé, montée entre-temps.
        let mut again = key.clone();
        again.mounted = vec!["/run/media/x".into()];
        assert!(again.same_device(&key));
        // La clé est retirée, un disque dur USB prend /dev/sdb.
        let mut other = key.clone();
        other.serial = Some("HDD-9".into());
        other.size = 1_000_000_000_000;
        other.name = "WD Elements".into();
        assert!(!other.same_device(&key));
        // Même modèle et même taille, autre exemplaire.
        let mut twin = key.clone();
        twin.serial = Some("KEY-2".into());
        assert!(!twin.same_device(&key));
        // La même clé rebranchée sur un autre chemin : à choisir de nouveau.
        let mut moved = key.clone();
        moved.path = "/dev/sdc".into();
        assert!(!moved.same_device(&key));
    }

    #[test]
    fn refuse_internal_small_or_system() {
        let mut d = usb(16_000_000_000);
        assert_eq!(d.refusal(11_814_305_792), None);
        d.size = 8_000_000_000;
        assert!(d.refusal(11_814_305_792).unwrap().starts_with("trop petit"));
        d.size = 64_000_000_000;
        d.mounted = vec!["/".into()];
        assert_eq!(d.refusal(1).as_deref(), Some("porte le système en cours"));
        for live in [
            "/run/live/medium",
            "/media/secmet-data",
            "/media/secmet-export",
        ] {
            d.mounted = vec![live.into()];
            assert_eq!(
                d.refusal(1).as_deref(),
                Some("porte le système en cours"),
                "{live}"
            );
        }
        d.mounted.clear();
        d.removable = false;
        assert_eq!(d.refusal(1).as_deref(), Some("disque interne"));
    }
}
