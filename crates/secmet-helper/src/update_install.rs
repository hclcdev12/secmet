//! `secmet-helper install-update <dossier> <paquet>` : installation d'une
//! mise à jour de SecMet, lancée en root par `pkexec` (Annexe N, §N.5).
//!
//! L'application télécharge le paquet et le vérifie, mais dans un dossier
//! de l'utilisateur : un programme du même compte pouvait y remplacer le
//! paquet pendant que l'administrateur tapait son mot de passe, et le
//! gestionnaire de paquets aurait installé en root un paquet quelconque
//! (audit de sécurité du 2026-12-07, M1). Ici, côté root, avant toute
//! installation :
//! - `SHA256SUMS`, sa signature et le paquet sont recopiés dans un dossier
//!   de root (`/var/cache/secmet-update`, 0700, recréé à chaque fois) ;
//!   ouverts sans suivre de lien, fichiers ordinaires seulement, tailles
//!   bornées ;
//! - la signature de `SHA256SUMS` est vérifiée avec les clés de version
//!   intégrées au helper (jamais une clé fournie par l'appelant) ;
//! - le paquet doit y être listé, avec l'empreinte de la copie de root ;
//! - son nom doit être celui d'un paquet SecMet d'une version strictement
//!   plus récente que celle du helper installé : pas de retour à une
//!   ancienne version signée, vulnérable.
//!
//! Puis `apt-get install` ou `dnf install` de la copie de root, supprimée
//! ensuite. La sortie du gestionnaire de paquets va à la sortie standard.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use secmet_attest::release::{self, SumsSignature};
use sha2::{Digest, Sha256};

/// Dossier de root où le paquet est recopié avant vérification.
pub const STAGE_DIR: &str = "/var/cache/secmet-update";
/// Taille maximale d'un paquet.
const MAX_PACKAGE: u64 = 256 * 1024 * 1024;
/// Taille maximale de `SHA256SUMS` et de sa signature.
const MAX_TEXT: u64 = 256 * 1024;

/// Gestionnaire de paquets du paquet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installer {
    /// `.deb` : `apt-get`.
    Apt,
    /// `.rpm` : `dnf`.
    Dnf,
}

/// Version et gestionnaire d'un nom de paquet SecMet publié :
/// `secmet_<X.Y.Z>.<distribution>_amd64.deb` ou
/// `secmet-<X.Y.Z>-1.fc<N>.x86_64.rpm`. Tout autre nom : `None`.
pub fn package_version(name: &str) -> Option<(Installer, String)> {
    let plain = |s: &str, extra: &[char]| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || extra.contains(&c))
    };
    let (installer, version) = if let Some(rest) = name
        .strip_prefix("secmet_")
        .and_then(|r| r.strip_suffix("_amd64.deb"))
    {
        // X.Y.Z puis « .distribution » : la version a trois champs.
        let mut parts = rest.splitn(4, '.');
        let (a, b, c, distro) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if !plain(distro, &['.']) {
            return None;
        }
        (Installer::Apt, format!("{a}.{b}.{c}"))
    } else {
        let rest = name.strip_prefix("secmet-")?.strip_suffix(".x86_64.rpm")?;
        let (version, release) = rest.split_once('-')?;
        let fedora = release.strip_prefix("1.fc")?;
        if fedora.is_empty() || !fedora.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        (Installer::Dnf, version.to_string())
    };
    release::is_newer(&version, "0.0.0").then_some((installer, version))
}

/// Ouvre `dir/name` sans suivre de lien et sans bloquer (tube), exige un
/// fichier ordinaire, en lit au plus `max` octets.
fn read_regular(dir: &Path, name: &str, max: u64) -> Result<Vec<u8>, String> {
    let path = dir.join(name);
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .map_err(|e| format!("{} : {e}", path.display()))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("{} : {e}", path.display()))?;
    if !meta.file_type().is_file() {
        return Err(format!("{} : pas un fichier ordinaire", path.display()));
    }
    if meta.len() > max {
        return Err(format!("{} : trop volumineux", path.display()));
    }
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{} : {e}", path.display()))?;
    if bytes.len() as u64 > max {
        return Err(format!("{} : trop volumineux", path.display()));
    }
    Ok(bytes)
}

/// Écrit `bytes` dans `dir/name` (création exclusive, 0600).
fn write_new(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let path = dir.join(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("{} : {e}", path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("{} : {e}", path.display()))?;
    Ok(path)
}

/// Paquet vérifié, recopié dans le dossier de root.
#[derive(Debug)]
pub struct Verified {
    /// Copie de root du paquet.
    pub package: PathBuf,
    /// Gestionnaire de paquets.
    pub installer: Installer,
    /// Version du paquet.
    pub version: String,
}

/// Recopie depuis `source` (dossier de l'utilisateur) dans `stage` (dossier
/// de root, vide), puis vérifie : signature de `SHA256SUMS` par une clé de
/// `trusted`, empreinte de la copie du paquet `name`, version strictement
/// plus récente que `installed`.
pub fn stage_and_verify(
    source: &Path,
    name: &str,
    stage: &Path,
    trusted: &[String],
    installed: &str,
) -> Result<Verified, String> {
    let (installer, version) = package_version(name)
        .ok_or_else(|| format!("« {name} » n'est pas un nom de paquet SecMet"))?;
    if !release::is_newer(&version, installed) {
        return Err(format!(
            "{name} : la version {version} n'est pas plus récente que la version installée \
             {installed} (retour en arrière refusé)"
        ));
    }
    let sums = read_regular(source, release::SUMS_FILE, MAX_TEXT)?;
    let sig = read_regular(source, release::SUMS_SIGNATURE_FILE, MAX_TEXT)?;
    let package = read_regular(source, name, MAX_PACKAGE)?;
    let sums_text =
        String::from_utf8(sums).map_err(|_| format!("{} illisible", release::SUMS_FILE))?;
    let sig: SumsSignature = serde_json::from_slice(&sig)
        .map_err(|_| format!("{} illisible", release::SUMS_SIGNATURE_FILE))?;
    let verified = release::verify_sums(&sig, &sums_text, trusted).map_err(|e| e.to_string())?;
    if !verified.trusted {
        return Err(format!("{} signé par une clé inconnue", release::SUMS_FILE));
    }
    let expected = release::parse_sums(&sums_text)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|e| e.name == name)
        .map(|e| e.sha256)
        .ok_or_else(|| format!("{name} absent de {}", release::SUMS_FILE))?;
    let actual = format!("{:x}", Sha256::digest(&package));
    if actual != expected {
        return Err(format!(
            "{name} : empreinte différente de {}",
            release::SUMS_FILE
        ));
    }
    let package = write_new(stage, name, &package)?;
    Ok(Verified {
        package,
        installer,
        version,
    })
}

/// Dossier de root vide, 0700 : l'ancien est retiré (jamais suivi : un lien
/// est retiré comme un fichier).
fn fresh_stage(stage: &Path) -> Result<(), String> {
    match fs::symlink_metadata(stage) {
        Ok(meta) if meta.file_type().is_dir() => fs::remove_dir_all(stage),
        Ok(_) => fs::remove_file(stage),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
    .map_err(|e| format!("{} : {e}", stage.display()))?;
    DirBuilder::new()
        .mode(0o700)
        .create(stage)
        .map_err(|e| format!("{} : {e}", stage.display()))
}

/// Point d'entrée : `install-update <dossier> <paquet>`. Code de sortie du
/// gestionnaire de paquets, 1 si la vérification refuse, 2 si l'appel est
/// mal formé.
pub fn main(args: &[String]) -> i32 {
    let [source, name] = args else {
        eprintln!("usage: secmet-helper install-update <dossier> <paquet>");
        return 2;
    };
    // SAFETY: lecture d'un identifiant, sans effet de bord.
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("install-update : à lancer en root (pkexec)");
        return 2;
    }
    let stage = Path::new(STAGE_DIR);
    let trusted: Vec<String> = release::RELEASE_PUBLIC_KEYS
        .iter()
        .map(|k| k.to_string())
        .collect();
    let verified = fresh_stage(stage).and_then(|()| {
        stage_and_verify(
            Path::new(source),
            name,
            stage,
            &trusted,
            env!("CARGO_PKG_VERSION"),
        )
    });
    let verified = match verified {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_dir_all(stage);
            eprintln!("mise à jour refusée : {e}");
            return 1;
        }
    };
    let package = verified.package.to_string_lossy().into_owned();
    let mut cmd = match verified.installer {
        Installer::Apt => {
            let mut c = Command::new("apt-get");
            c.args(["install", "-y", &package])
                .env("DEBIAN_FRONTEND", "noninteractive");
            c
        }
        Installer::Dnf => {
            let mut c = Command::new("dnf");
            c.args(["install", "-y", &package]);
            c
        }
    };
    println!(
        "SecMet {} : paquet vérifié en root ({}), installation",
        verified.version, STAGE_DIR
    );
    let status = cmd.status();
    let _ = fs::remove_dir_all(stage);
    match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("gestionnaire de paquets : {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use secmet_attest::sign::SigningIdentity;

    const DEB: &str = "secmet_0.6.8.ubuntu24.04_amd64.deb";

    #[test]
    fn package_names() {
        assert_eq!(package_version(DEB), Some((Installer::Apt, "0.6.8".into())));
        assert_eq!(
            package_version("secmet_0.6.10.ubuntu22.04_amd64.deb"),
            Some((Installer::Apt, "0.6.10".into()))
        );
        assert_eq!(
            package_version("secmet-0.6.8-1.fc44.x86_64.rpm"),
            Some((Installer::Dnf, "0.6.8".into()))
        );
        for bad in [
            "secmet_0.6.8_amd64.deb",
            "secmet_0.6.8.Ubuntu_amd64.deb",
            "secmet_0.6.8.ubuntu24.04/../x_amd64.deb",
            "secmet_a.b.c.ubuntu24.04_amd64.deb",
            "secmet-0.6.8-2.fc44.x86_64.rpm",
            "secmet-0.6.8-1.fc.x86_64.rpm",
            "secmet-key-writer_0.6.8_x86_64.AppImage",
            "../secmet_0.6.8.ubuntu24.04_amd64.deb",
        ] {
            assert_eq!(package_version(bad), None, "{bad}");
        }
    }

    struct Release {
        source: tempfile::TempDir,
        stage: tempfile::TempDir,
        trusted: Vec<String>,
    }

    /// Dossier de l'utilisateur avec un paquet, `SHA256SUMS` signé.
    fn release(name: &str, content: &[u8]) -> Release {
        let identity = SigningIdentity::from_seed(&[7u8; 32]);
        let source = tempfile::tempdir().unwrap();
        fs::write(source.path().join(name), content).unwrap();
        let sums = format!("{:x}  {name}\n", Sha256::digest(content));
        fs::write(source.path().join(release::SUMS_FILE), &sums).unwrap();
        let sig = release::sign_sums(&identity, &sums);
        fs::write(
            source.path().join(release::SUMS_SIGNATURE_FILE),
            serde_json::to_string(&sig).unwrap(),
        )
        .unwrap();
        Release {
            source,
            stage: tempfile::tempdir().unwrap(),
            trusted: vec![identity.public_key_hex()],
        }
    }

    fn run(r: &Release, name: &str, installed: &str) -> Result<Verified, String> {
        stage_and_verify(r.source.path(), name, r.stage.path(), &r.trusted, installed)
    }

    #[test]
    fn a_signed_newer_package_is_copied_and_verified() {
        let r = release(DEB, b"paquet");
        let v = run(&r, DEB, "0.6.7").unwrap();
        assert_eq!(v.package, r.stage.path().join(DEB));
        assert_eq!(fs::read(&v.package).unwrap(), b"paquet");
        assert_eq!(v.installer, Installer::Apt);
    }

    /// Paquet remplacé après le téléchargement (pendant la demande de mot
    /// de passe) : son empreinte n'est plus celle de `SHA256SUMS`.
    #[test]
    fn a_swapped_package_is_refused() {
        let r = release(DEB, b"paquet");
        fs::write(r.source.path().join(DEB), b"autre chose").unwrap();
        assert!(run(&r, DEB, "0.6.7").unwrap_err().contains("empreinte"));
        assert!(!r.stage.path().join(DEB).exists());
    }

    #[test]
    fn an_unknown_signing_key_is_refused() {
        let mut r = release(DEB, b"paquet");
        r.trusted = vec!["ab".repeat(32)];
        assert!(run(&r, DEB, "0.6.7").unwrap_err().contains("clé inconnue"));
    }

    /// Ancienne version signée (vulnérable) : refusée.
    #[test]
    fn a_downgrade_is_refused() {
        let r = release(DEB, b"paquet");
        assert!(run(&r, DEB, "0.6.8")
            .unwrap_err()
            .contains("retour en arrière"));
        assert!(run(&r, DEB, "0.6.9").is_err());
    }

    #[test]
    fn links_and_special_files_are_refused() {
        let r = release(DEB, b"paquet");
        let real = r.source.path().join("vrai.deb");
        fs::rename(r.source.path().join(DEB), &real).unwrap();
        std::os::unix::fs::symlink(&real, r.source.path().join(DEB)).unwrap();
        assert!(run(&r, DEB, "0.6.7").is_err());

        let r = release(DEB, b"paquet");
        fs::remove_file(r.source.path().join(DEB)).unwrap();
        let c = std::ffi::CString::new(r.source.path().join(DEB).to_str().unwrap()).unwrap();
        // SAFETY: chemin valide, terminé par NUL.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert!(run(&r, DEB, "0.6.7")
            .unwrap_err()
            .contains("pas un fichier ordinaire"));
    }

    #[test]
    fn a_package_missing_from_the_sums_is_refused() {
        let other = "secmet_0.6.9.ubuntu24.04_amd64.deb";
        let r = release(DEB, b"paquet");
        fs::write(r.source.path().join(other), b"paquet").unwrap();
        assert!(run(&r, other, "0.6.7").unwrap_err().contains("absent"));
    }

    #[test]
    fn the_stage_is_recreated_empty_and_private() {
        let parent = tempfile::tempdir().unwrap();
        let stage = parent.path().join("stage");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("reste"), b"x").unwrap();
        fresh_stage(&stage).unwrap();
        assert_eq!(fs::read_dir(&stage).unwrap().count(), 0);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&stage).unwrap().permissions().mode() & 0o777,
            0o700
        );
        // Lien à la place du dossier : retiré, jamais suivi.
        let target = parent.path().join("cible");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("garde"), b"x").unwrap();
        fs::remove_dir_all(&stage).unwrap();
        std::os::unix::fs::symlink(&target, &stage).unwrap();
        fresh_stage(&stage).unwrap();
        assert!(target.join("garde").exists());
        assert!(fs::symlink_metadata(&stage).unwrap().is_dir());
    }

    /// Le refus de retour en arrière compare à la version du helper : elle
    /// doit rester celle du produit (Cargo.toml racine), sinon le refus est
    /// inopérant ou bloque toute mise à jour.
    #[test]
    fn helper_version_is_the_product_version() {
        let root = include_str!("../../../Cargo.toml");
        let line = format!("version = \"{}\"", env!("CARGO_PKG_VERSION"));
        assert!(
            root.lines().any(|l| l.trim() == line),
            "secmet-helper {} ≠ version de SecMet (Cargo.toml)",
            env!("CARGO_PKG_VERSION")
        );
    }
}
