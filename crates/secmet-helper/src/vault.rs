//! Enregistrement durable du mot de passe ATA Security avant qu'il soit posé
//! sur le disque. Si le helper meurt entre SET PASSWORD et la fin de l'erase,
//! le mot de passe reste récupérable ici (fichier `0600` dans un répertoire
//! `0700`, `fsync` du fichier puis du répertoire avant la commande).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use secmet_device::ata::security::Password;

/// Répertoire par défaut.
pub const DEFAULT_DIR: &str = "/var/lib/secmet/ata-security";
/// Sous-dossier du coffre sur la clé.
pub const KEY_VAULT_SUBDIR: &str = "vault";

/// Point de montage de la partition de données de la clé démarrée, posé
/// par fstab et contrôlé par `secmet-key-mounts` (le montage vient du disque
/// démarré, jamais d'une autre clé). Aucun utilisateur ne peut monter là :
/// udisks monte sous `/media/<utilisateur>/`.
pub const KEY_DATA_MOUNT: &str = "/media/secmet-data";

/// Où vit le coffre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// Dossier sûr.
    Dir(PathBuf),
    /// Sur la clé, aucun coffre durable n'est sûr : le mot de passe d'un
    /// SECURITY ERASE interrompu serait perdu (mémoire) ou posé sur un
    /// support douteux. L'étape ATA Security est alors refusée avant de
    /// toucher au disque, le plan passe à son repli.
    Unavailable(String),
}

/// Dossier effectif du coffre : `/media/secmet-data/vault` quand le système
/// a démarré depuis une clé SecMet, sinon `default`.
///
/// Sur un système live, `/var/lib` est en mémoire : un SECURITY ERASE
/// interrompu par une coupure laisserait le disque verrouillé avec un mot
/// de passe perdu au redémarrage. Sur la clé, le coffre suit la machine,
/// sur la partition de données de la clé DÉMARRÉE : son point de montage
/// fixe, monté depuis le disque du support live (audit de sécurité du
/// 2026-12-07, H2 : l'étiquette `SECMET-DATA` désignait n'importe quel
/// système de fichiers monté sous ce nom, y compris une image fabriquée).
/// Sur un poste installé, une clé SecMet branchée n'est qu'un disque parmi
/// d'autres : le coffre reste sur le poste.
pub fn resolve(default: &Path) -> Location {
    if !running_on_secmet_key() {
        return Location::Dir(default.to_path_buf());
    }
    let mountinfo = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    match key_mount(&mountinfo, Path::new("/sys/class/block")) {
        Err(e) => Location::Unavailable(e),
        Ok(mount) => match secure_key_dir(&mount) {
            Ok(dir) => Location::Dir(dir),
            Err(e) => Location::Unavailable(format!("{} : {e}", mount.display())),
        },
    }
}

/// Lanceur de session de l'image de la clé SecMet (`packaging/live/overlay`) :
/// présent uniquement dans le système live de la clé, jamais dans un paquet
/// installé. `boot=live` seul ne suffirait pas : d'autres systèmes live
/// (démarrage réseau d'un banc, par exemple) le portent aussi.
pub const LIVE_MARKER: &str = "/usr/local/bin/secmet-live";

/// Vrai si le système en cours est celui de la clé SecMet.
pub fn running_on_secmet_key() -> bool {
    Path::new(LIVE_MARKER).is_file()
}

/// Source (périphérique) du dernier montage sur `target` dans `mountinfo`
/// (format de `/proc/self/mountinfo` : le dernier montage empilé est celui
/// qu'on voit).
fn mount_source<'a>(mountinfo: &'a str, target: &str) -> Option<&'a str> {
    mountinfo.lines().rev().find_map(|line| {
        let (left, right) = line.split_once(" - ")?;
        let point = left.split_whitespace().nth(4)?;
        (point.replace("\\040", " ") == target).then(|| right.split_whitespace().nth(1))?
    })
}

/// Disque qui porte le périphérique `/dev/<part>` (lui-même s'il n'est pas
/// une partition), d'après sysfs (`class_block` : `/sys/class/block`).
fn disk_of(class_block: &Path, device: &str) -> Option<String> {
    let name = device.strip_prefix("/dev/")?;
    let node = class_block.join(name);
    if node.join("partition").exists() {
        // …/block/sdb/sdb2 : le dossier parent de la partition est son disque.
        let real = fs::canonicalize(&node).ok()?;
        Some(real.parent()?.file_name()?.to_str()?.to_string())
    } else if node.exists() {
        Some(name.to_string())
    } else {
        None
    }
}

/// Montage de la partition de données de la clé démarrée : le point fixe
/// [`KEY_DATA_MOUNT`], et, si le support live est un disque (démarrage sans
/// copie en mémoire), une partition de ce même disque.
pub fn key_mount(mountinfo: &str, class_block: &Path) -> Result<PathBuf, String> {
    let source = mount_source(mountinfo, KEY_DATA_MOUNT)
        .ok_or_else(|| format!("partition de données non montée sur {KEY_DATA_MOUNT}"))?;
    if let Some(medium) = mount_source(mountinfo, "/run/live/medium") {
        if medium.starts_with("/dev/") {
            let boot = disk_of(class_block, medium);
            let data = disk_of(class_block, source);
            if boot.is_none() || boot != data {
                return Err(format!(
                    "{KEY_DATA_MOUNT} ({source}) n'est pas sur le disque démarré ({medium})"
                ));
            }
        }
    }
    Ok(PathBuf::from(KEY_DATA_MOUNT))
}

/// `<mount>/vault`, créé `0700` par root s'il n'existe pas. Refusé si la
/// racine du montage est inscriptible par d'autres que root (un utilisateur
/// pourrait remplacer `vault` par un lien), si `vault` est un lien
/// symbolique, n'appartient pas à root ou n'est pas en `0700`.
pub fn secure_key_dir(mount: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let root = fs::symlink_metadata(mount)?;
    if !root.is_dir() || root.uid() != 0 || root.mode() & 0o022 != 0 {
        return Err(io::Error::other(
            "racine du montage : propriété root et mode sans écriture groupe/autres attendus",
        ));
    }
    let dir = mount.join(KEY_VAULT_SUBDIR);
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        Err(e) => return Err(e),
        Ok(_) => {}
    }
    let meta = fs::symlink_metadata(&dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(io::Error::other(
            "vault : lien symbolique ou pas un dossier",
        ));
    }
    if meta.uid() != 0 || meta.mode() & 0o777 != 0o700 {
        return Err(io::Error::other(
            "vault : propriété root et mode 0700 attendus",
        ));
    }
    Ok(dir)
}

/// Coffre des mots de passe en attente.
#[derive(Debug, Clone)]
pub struct PasswordVault {
    location: Location,
}

/// Ouvre sans jamais suivre de lien symbolique.
fn no_follow() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.custom_flags(libc::O_NOFOLLOW);
    options
}

/// Nom de fichier d'un numéro de série : son encodage hexadécimal, sans
/// collision (audit de sécurité du 2026-12-07, L6 : « AB-1 », « AB_1 » et
/// « AB 1 » partageaient un fichier, et la levée automatique aurait pu
/// présenter le mot de passe d'un autre disque).
fn encoded(serial: &str) -> String {
    serial.bytes().map(|b| format!("{b:02x}")).collect()
}

/// Ancien nom (jusqu'à la 0.6.7), relu seulement s'il n'y a rien sous le
/// nouveau : un disque verrouillé avant la mise à jour reste récupérable.
fn legacy(serial: &str) -> String {
    serial
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

impl PasswordVault {
    /// Coffre dans `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            location: Location::Dir(dir.into()),
        }
    }

    /// Coffre à l'emplacement résolu (voir [`resolve`]).
    pub fn at(location: Location) -> Self {
        Self { location }
    }

    /// Répertoire, s'il est utilisable.
    pub fn dir(&self) -> Option<&Path> {
        match &self.location {
            Location::Dir(dir) => Some(dir),
            Location::Unavailable(_) => None,
        }
    }

    fn file_for(dir: &Path, serial: &str) -> PathBuf {
        dir.join(format!("{}.pw", encoded(serial)))
    }

    /// Fichier existant de `serial` : nouveau nom, sinon ancien.
    fn existing(dir: &Path, serial: &str) -> Option<PathBuf> {
        let new = Self::file_for(dir, serial);
        if fs::symlink_metadata(&new).is_ok() {
            return Some(new);
        }
        let old = dir.join(format!("{}.pw", legacy(serial)));
        fs::symlink_metadata(&old).is_ok().then_some(old)
    }

    fn ensure_dir(dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let meta = fs::symlink_metadata(dir)?;
        if meta.file_type().is_symlink() {
            return Err(io::Error::other("coffre : lien symbolique"));
        }
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
    }

    /// Enregistre durablement le mot de passe de `serial`. Rend la main
    /// seulement quand le fichier et le répertoire sont synchronisés.
    /// Refusé si le coffre n'est pas utilisable : l'étape ATA Security ne
    /// pose alors aucun mot de passe.
    pub fn store(&self, serial: &str, password: &Password) -> io::Result<PathBuf> {
        let dir = match &self.location {
            Location::Dir(dir) => dir,
            Location::Unavailable(why) => {
                return Err(io::Error::other(format!(
                    "coffre des mots de passe ATA indisponible ({why}) : ATA Security non lancé"
                )))
            }
        };
        Self::ensure_dir(dir)?;
        let final_path = Self::file_for(dir, serial);
        let tmp_path = final_path.with_extension("pw.tmp");
        // Reste d'une tentative interrompue (ou lien posé) : retiré, jamais
        // suivi ; puis création exclusive.
        match fs::remove_file(&tmp_path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        {
            let mut file = no_follow()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp_path)?;
            file.write_all(password.bytes())?;
            file.sync_all()?;
        }
        fs::rename(&tmp_path, &final_path)?;
        File::open(dir)?.sync_all()?;
        Ok(final_path)
    }

    /// Relit le mot de passe de `serial`, s'il existe.
    pub fn load(&self, serial: &str) -> io::Result<Option<Password>> {
        let Some(dir) = self.dir() else {
            return Ok(None);
        };
        let Some(path) = Self::existing(dir, serial) else {
            return Ok(None);
        };
        let mut file = match no_follow().read(true).open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut bytes = zeroize::Zeroizing::new([0u8; 32]);
        file.read_exact(bytes.as_mut())?;
        Ok(Some(Password::from_bytes(*bytes)))
    }

    /// Met de côté l'enregistrement de `serial` après un refus du disque :
    /// il n'est plus retenté automatiquement (le compteur de tentatives ATA
    /// est précieux) mais reste consultable (`<nom>.pw.failed`).
    pub fn mark_failed(&self, serial: &str) -> io::Result<()> {
        let Some(dir) = self.dir() else {
            return Ok(());
        };
        let Some(path) = Self::existing(dir, serial) else {
            return Ok(());
        };
        match fs::rename(&path, path.with_extension("pw.failed")) {
            Ok(()) => File::open(dir)?.sync_all(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Retire l'enregistrement de `serial` (après un erase réussi).
    pub fn remove(&self, serial: &str) -> io::Result<()> {
        let Some(dir) = self.dir() else {
            return Ok(());
        };
        let Some(path) = Self::existing(dir, serial) else {
            return Ok(());
        };
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        File::open(dir)?.sync_all()
    }

    /// Noms des fichiers ayant un mot de passe en attente (sans `.pw`).
    pub fn pending(&self) -> io::Result<Vec<String>> {
        let mut out = Vec::new();
        let Some(dir) = self.dir() else {
            return Ok(out);
        };
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e),
        };
        for entry in entries.flatten() {
            if let Some(name) = entry
                .file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".pw"))
            {
                out.push(name.to_string());
            }
        }
        out.sort();
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn store_load_remove_round_trip_with_restricted_modes() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = PasswordVault::new(tmp.path().join("vault"));
        assert!(vault.pending().unwrap().is_empty());
        let password = Password::from_ascii("hunter2").unwrap();
        let path = vault.store("WD-WX/11 22", &password).unwrap();
        assert_eq!(path.file_name().unwrap(), "57442d57582f3131203232.pw");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(vault.dir().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(vault.pending().unwrap(), ["57442d57582f3131203232"]);
        let loaded = vault.load("WD-WX/11 22").unwrap().unwrap();
        assert_eq!(loaded.bytes(), password.bytes());
        assert!(vault.load("other").unwrap().is_none());
        vault.remove("WD-WX/11 22").unwrap();
        vault.remove("WD-WX/11 22").unwrap();
        assert!(vault.load("WD-WX/11 22").unwrap().is_none());
        assert!(!path.with_extension("pw.tmp").exists());
    }

    /// L6 : des numéros de série que l'ancien nom confondait ont chacun
    /// leur fichier.
    #[test]
    fn serials_that_used_to_collide_keep_their_own_password() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = PasswordVault::new(tmp.path().join("vault"));
        let a = Password::from_ascii("aaaa").unwrap();
        let b = Password::from_ascii("bbbb").unwrap();
        vault.store("AB-1", &a).unwrap();
        vault.store("AB_1", &b).unwrap();
        assert!(vault.load("AB 1").unwrap().is_none());
        assert_eq!(vault.load("AB-1").unwrap().unwrap().bytes(), a.bytes());
        assert_eq!(vault.load("AB_1").unwrap().unwrap().bytes(), b.bytes());
        vault.remove("AB-1").unwrap();
        assert_eq!(vault.load("AB_1").unwrap().unwrap().bytes(), b.bytes());
    }

    /// Un mot de passe enregistré par une version précédente (ancien nom)
    /// reste relu, levé et mis de côté.
    #[test]
    fn a_password_stored_under_the_old_name_is_still_found() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("vault");
        fs::create_dir_all(&dir).unwrap();
        let password = Password::from_ascii("legacy").unwrap();
        fs::write(dir.join("WD_WX_11_22.pw"), password.bytes()).unwrap();
        let vault = PasswordVault::new(&dir);
        assert_eq!(
            vault.load("WD-WX/11 22").unwrap().unwrap().bytes(),
            password.bytes()
        );
        vault.mark_failed("WD-WX/11 22").unwrap();
        assert!(dir.join("WD_WX_11_22.pw.failed").exists());
        assert!(vault.load("WD-WX/11 22").unwrap().is_none());
    }

    /// H2 : un lien posé dans le coffre n'est jamais suivi, ni à
    /// l'écriture ni à la lecture.
    #[test]
    fn links_in_the_vault_are_never_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("vault");
        fs::create_dir_all(&dir).unwrap();
        let victim = tmp.path().join("victim");
        fs::write(&victim, "intact").unwrap();
        let vault = PasswordVault::new(&dir);
        let name = format!("{}.pw", encoded("S1"));
        std::os::unix::fs::symlink(&victim, dir.join(format!("{name}.tmp"))).unwrap();
        vault
            .store("S1", &Password::from_ascii("x").unwrap())
            .unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "intact");
        let name2 = format!("{}.pw", encoded("S2"));
        let secret = tmp.path().join("secret");
        fs::write(&secret, [7u8; 32]).unwrap();
        std::os::unix::fs::symlink(&secret, dir.join(name2)).unwrap();
        assert!(vault.load("S2").is_err());
    }

    /// Coffre indisponible (clé sans partition de données sûre) : aucun
    /// mot de passe n'est enregistré, donc aucun n'est posé.
    #[test]
    fn an_unavailable_vault_refuses_to_store() {
        let vault = PasswordVault::at(Location::Unavailable("test".into()));
        let err = vault
            .store("S1", &Password::from_ascii("x").unwrap())
            .unwrap_err();
        assert!(err.to_string().contains("indisponible"), "{err}");
        assert!(vault.load("S1").unwrap().is_none());
        vault.remove("S1").unwrap();
        vault.mark_failed("S1").unwrap();
        assert!(vault.pending().unwrap().is_empty());
    }

    const MOUNTINFO: &str = "\
25 1 0:22 / /run/live/medium ro,noatime - vfat /dev/sdb1 ro
40 1 8:18 / /media/secmet-data rw,relatime - ext4 /dev/sdb2 rw
";

    fn fake_class_block(tmp: &Path) -> PathBuf {
        let devices = tmp.join("devices");
        for (disk, parts) in [("sdb", ["sdb1", "sdb2"]), ("sdc", ["sdc1", "sdc2"])] {
            for part in parts {
                fs::create_dir_all(devices.join(disk).join(part)).unwrap();
                fs::write(devices.join(disk).join(part).join("partition"), "1").unwrap();
            }
        }
        let class = tmp.join("class");
        fs::create_dir_all(&class).unwrap();
        for (disk, part) in [
            ("sdb", "sdb1"),
            ("sdb", "sdb2"),
            ("sdc", "sdc1"),
            ("sdc", "sdc2"),
        ] {
            std::os::unix::fs::symlink(devices.join(disk).join(part), class.join(part)).unwrap();
        }
        for disk in ["sdb", "sdc"] {
            std::os::unix::fs::symlink(devices.join(disk), class.join(disk)).unwrap();
        }
        class
    }

    /// H2 : le coffre est sur la partition montée au point fixe, depuis le
    /// disque démarré ; une partition d'une autre clé, ou rien de monté,
    /// rendent le coffre indisponible.
    #[test]
    fn the_vault_is_on_the_booted_key_only() {
        let tmp = tempfile::tempdir().unwrap();
        let class = fake_class_block(tmp.path());
        assert_eq!(
            key_mount(MOUNTINFO, &class).unwrap(),
            PathBuf::from(KEY_DATA_MOUNT)
        );
        let other = MOUNTINFO.replace("/dev/sdb2", "/dev/sdc2");
        assert!(key_mount(&other, &class)
            .unwrap_err()
            .contains("pas sur le disque démarré"));
        // Remonté par-dessus depuis l'autre clé : le dernier montage compte.
        let stacked =
            format!("{MOUNTINFO}41 40 8:34 / /media/secmet-data rw - ext4 /dev/sdc2 rw\n");
        assert!(key_mount(&stacked, &class).is_err());
        let unmounted = "25 1 0:22 / /run/live/medium ro - vfat /dev/sdb1 ro\n";
        assert!(key_mount(unmounted, &class)
            .unwrap_err()
            .contains("non montée"));
        // Copie en mémoire (toram) : pas de disque démarré connu, le point
        // fixe suffit (secmet-key-mounts a exigé une étiquette unique).
        let toram = "40 1 8:18 / /media/secmet-data rw - ext4 /dev/sdc2 rw\n";
        assert!(key_mount(toram, &class).is_ok());
    }
}

#[cfg(test)]
mod key_dir_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    /// Une racine de montage appartenant à l'utilisateur (ou inscriptible
    /// par d'autres) est refusée : le coffre reste sur `/var/lib`. Lancé
    /// sans privilège, le dossier temporaire appartient au testeur.
    #[test]
    fn user_owned_mount_root_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        if unsafe_is_root() {
            return; // un test root créerait un vrai dossier : non couvert ici
        }
        let err = secure_key_dir(tmp.path()).unwrap_err();
        assert!(err.to_string().contains("racine du montage"));
    }

    /// Hors de la clé (poste de développement, banc installé), le coffre
    /// reste dans le dossier par défaut même si une clé est branchée.
    #[test]
    fn off_the_key_the_default_dir_is_kept() {
        if Path::new(LIVE_MARKER).is_file() {
            return; // test lancé sur la clé elle-même : non couvert ici
        }
        assert_eq!(
            resolve(Path::new("/var/lib/secmet/x")),
            Location::Dir(PathBuf::from("/var/lib/secmet/x"))
        );
    }

    fn unsafe_is_root() -> bool {
        std::fs::metadata("/proc/self")
            .map(|m| {
                use std::os::unix::fs::MetadataExt;
                m.uid() == 0
            })
            .unwrap_or(false)
    }
}
