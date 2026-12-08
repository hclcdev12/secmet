//! Retrait de la zone cachée (HPA) d'un disque SATA, jusqu'à son prochain
//! cycle d'alimentation.
//!
//! Un `SET MAX ADDRESS` envoyé depuis l'espace utilisateur n'est pas suivi
//! par libata : la taille vue par le noyau ne change pas, et un disque dont
//! la taille change sous lui peut être déconnecté à la revalidation
//! suivante. SecMet fait donc faire le retrait par le noyau, comme la clé
//! (`libata.ignore_hpa=1`) mais pour ce seul disque et à la demande :
//!
//! 1. `ignore_hpa` passe à 1 (paramètre du module libata, modifiable à chaud) ;
//! 2. le disque est retiré du noyau (`device/delete`) puis son port est
//!    rebalayé (`scsi_host/hostN/scan`) : libata le reconfigure et, avec
//!    `ignore_hpa`, retire sa HPA (SET MAX ADDRESS volatile, rien n'est écrit
//!    sur le média) ;
//! 3. `ignore_hpa` reprend sa valeur d'origine, quoi qu'il arrive.
//!
//! Le disque revient, souvent sous le même nom, avec toute sa capacité
//! native ; le jeton de session ne vaut plus (numéro de périphérique
//! nouveau), l'application refait l'inventaire. Un HPA verrouillé par le
//! BIOS (SET MAX FREEZE LOCK) reste : le disque revient tel quel.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use secmet_device::sysfs::SysfsPaths;

use crate::error::{HelperError, Result};

/// Emplacement sysfs d'un disque SCSI rattaché à libata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScsiAddress {
    /// Hôte SCSI (`3` pour `host3`).
    pub host: u32,
    /// Canal.
    pub channel: u32,
    /// Cible.
    pub target: u32,
    /// Unité logique.
    pub lun: u32,
}

impl ScsiAddress {
    /// `H:C:T:L`.
    pub fn hctl(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.host, self.channel, self.target, self.lun
        )
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(':').map(|p| p.parse::<u32>().ok());
        let address = Self {
            host: parts.next()??,
            channel: parts.next()??,
            target: parts.next()??,
            lun: parts.next()??,
        };
        parts.next().is_none().then_some(address)
    }
}

/// Adresse SCSI de `name` s'il est servi par libata (SATA/PATA natif) ;
/// `None` derrière un pont USB, un contrôleur SAS ou pour un NVMe.
pub fn libata_address(paths: &SysfsPaths, name: &str) -> Option<ScsiAddress> {
    let device = fs::canonicalize(paths.sys.join("block").join(name).join("device")).ok()?;
    let through_libata = device.components().any(|c| {
        c.as_os_str()
            .to_str()
            .and_then(|s| s.strip_prefix("ata"))
            .is_some_and(|n| !n.is_empty() && n.chars().all(|ch| ch.is_ascii_digit()))
    });
    if !through_libata {
        return None;
    }
    ScsiAddress::parse(device.file_name()?.to_str()?)
}

fn ignore_hpa_path(paths: &SysfsPaths) -> PathBuf {
    paths.sys.join("module/libata/parameters/ignore_hpa")
}

fn write(path: &Path, value: &str) -> Result<()> {
    fs::write(path, value)
        .map_err(|e| HelperError::io(format!("écriture de {}", path.display()), e))
}

/// Un seul retrait à la fois : deux retraits entrelacés liraient chacun
/// la valeur posée par l'autre comme « valeur d'origine » et laisseraient
/// `ignore_hpa` à 1.
static REPROBE: Mutex<()> = Mutex::new(());

/// Remet `ignore_hpa` à sa valeur d'origine en sortie de portée, y compris
/// sur une erreur : le réglage du noyau ne doit jamais rester modifié.
struct IgnoreHpa {
    path: PathBuf,
    previous: String,
}

impl IgnoreHpa {
    fn enable(paths: &SysfsPaths) -> Result<Self> {
        let path = ignore_hpa_path(paths);
        let previous = fs::read_to_string(&path)
            .map_err(|e| HelperError::io(format!("lecture de {}", path.display()), e))?
            .trim()
            .to_string();
        write(&path, "1")?;
        Ok(Self { path, previous })
    }
}

impl Drop for IgnoreHpa {
    fn drop(&mut self) {
        if let Err(e) = fs::write(&self.path, &self.previous) {
            eprintln!(
                "[secmet-helper] ignore_hpa n'a pas pu reprendre sa valeur {} : {e}",
                self.previous
            );
        }
    }
}

/// Nom du disque revenu à `address`, s'il est revenu.
fn block_name_at(paths: &SysfsPaths, address: &ScsiAddress) -> Option<String> {
    let dir = paths
        .sys
        .join("class/scsi_device")
        .join(address.hctl())
        .join("device/block");
    fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .next()
}

/// Retire `name` du noyau et le fait redécouvrir avec `ignore_hpa` actif ;
/// renvoie le nom sous lequel il revient. L'appelant a vérifié l'identité
/// et l'absence de protection, et ne tient aucun descripteur sur le disque.
pub fn reprobe_without_hpa(
    paths: &SysfsPaths,
    name: &str,
    address: &ScsiAddress,
    timeout: Duration,
) -> Result<String> {
    let _one_at_a_time = REPROBE.lock().unwrap_or_else(|e| e.into_inner());
    let _ignore_hpa = IgnoreHpa::enable(paths)?;
    write(
        &paths.sys.join("block").join(name).join("device/delete"),
        "1",
    )?;
    let scan = paths
        .sys
        .join("class/scsi_host")
        .join(format!("host{}", address.host))
        .join("scan");
    let wanted = format!("{} {} {}", address.channel, address.target, address.lun);
    if write(&scan, &wanted).is_err() {
        // Le disque est retiré : un balayage complet de l'hôte, puis, à
        // défaut, seul un rebranchement le fera revenir.
        write(&scan, "- - -").map_err(|_| {
            HelperError::Refused(format!(
                "le disque a été retiré mais le port {} n'a pas pu être rebalayé : \
                 rebrancher le disque ou redémarrer le poste",
                address.hctl()
            ))
        })?;
    }
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(back) = block_name_at(paths, address) {
            if paths.dev.join(&back).exists() {
                return Ok(back);
            }
        }
        if Instant::now() >= deadline {
            return Err(HelperError::Refused(format!(
                "le disque n'est pas revenu sur le port {} après {} s : refaire un inventaire \
                 (Rafraîchir), ou le rebrancher",
                address.hctl(),
                timeout.as_secs()
            )));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    struct FakeSys {
        _tmp: tempfile::TempDir,
        paths: SysfsPaths,
    }

    /// sysfs simulé : `name` rattaché à libata (port ata4, hôte 3) ou à un
    /// pont USB, paramètre `ignore_hpa` à 0.
    fn fake(name: &str, libata: bool) -> FakeSys {
        let tmp = tempfile::tempdir().unwrap();
        let sys = tmp.path().join("sys");
        let dev = tmp.path().join("dev");
        let parent = if libata {
            "devices/pci0000:00/0000:00:1f.2/ata4/host3/target3:0:0/3:0:0:0"
        } else {
            "devices/pci0000:00/0000:00:14.0/usb2/2-1/2-1:1.0/host6/target6:0:0/6:0:0:0"
        };
        let device = sys.join(parent);
        fs::create_dir_all(&device).unwrap();
        fs::write(device.join("delete"), "").unwrap();
        fs::create_dir_all(sys.join("block").join(name)).unwrap();
        std::os::unix::fs::symlink(&device, sys.join("block").join(name).join("device")).unwrap();
        fs::create_dir_all(sys.join("module/libata/parameters")).unwrap();
        fs::write(sys.join("module/libata/parameters/ignore_hpa"), "0\n").unwrap();
        fs::create_dir_all(sys.join("class/scsi_host/host3")).unwrap();
        fs::write(sys.join("class/scsi_host/host3/scan"), "").unwrap();
        fs::create_dir_all(&dev).unwrap();
        FakeSys {
            paths: SysfsPaths {
                sys,
                proc: tmp.path().join("proc"),
                dev,
            },
            _tmp: tmp,
        }
    }

    #[test]
    fn only_libata_disks_have_an_address() {
        let sata = fake("sdc", true);
        let address = libata_address(&sata.paths, "sdc").unwrap();
        assert_eq!(address.hctl(), "3:0:0:0");
        assert_eq!(address.host, 3);
        let usb = fake("sdd", false);
        assert_eq!(libata_address(&usb.paths, "sdd"), None);
        assert_eq!(libata_address(&sata.paths, "nvme0n1"), None);
        assert_eq!(ScsiAddress::parse("3:0:0"), None);
        assert_eq!(ScsiAddress::parse("3:0:0:0:1"), None);
    }

    #[test]
    fn the_disk_is_deleted_rescanned_and_the_kernel_setting_restored() {
        let f = fake("sdc", true);
        let address = libata_address(&f.paths, "sdc").unwrap();
        // Le noyau ne le rend pas : délai dépassé, réglage rétabli.
        let err = reprobe_without_hpa(&f.paths, "sdc", &address, Duration::from_millis(300))
            .unwrap_err()
            .to_string();
        assert!(err.contains("n'est pas revenu"), "{err}");
        let sys = &f.paths.sys;
        let param = sys.join("module/libata/parameters/ignore_hpa");
        assert_eq!(fs::read_to_string(&param).unwrap(), "0");
        let device = fs::canonicalize(sys.join("block/sdc/device")).unwrap();
        assert_eq!(fs::read_to_string(device.join("delete")).unwrap(), "1");
        assert_eq!(
            fs::read_to_string(sys.join("class/scsi_host/host3/scan")).unwrap(),
            "0 0 0"
        );

        // Le disque revient sous un autre nom : il est retrouvé à son port.
        fs::create_dir_all(sys.join("class/scsi_device/3:0:0:0/device/block/sdd")).unwrap();
        fs::write(f.paths.dev.join("sdd"), "").unwrap();
        let back = reprobe_without_hpa(&f.paths, "sdc", &address, Duration::from_secs(2)).unwrap();
        assert_eq!(back, "sdd");
        assert_eq!(fs::read_to_string(&param).unwrap(), "0");
    }
}
