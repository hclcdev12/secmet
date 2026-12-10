//! Linux : disques par `lsblk --json`, écriture directe sur `/dev/sdX`
//! ouvert en exclusif (`O_EXCL` : refusé tant qu'une partition est
//! montée), relance privilégiée par `pkexec`.

use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::disks::Disk;

// <linux/fs.h>, x86_64 et toutes architectures : _IO(0x12, n) sans taille.
const BLKRRPART: libc::c_ulong = 0x125f;
const BLKFLSBUF: libc::c_ulong = 0x1261;
// _IOR(0x12, 114, size_t) : taille 8 sur les architectures 64 bits.
#[cfg(target_pointer_width = "64")]
const BLKGETSIZE64: libc::c_ulong = 0x8008_1272;
#[cfg(target_pointer_width = "32")]
const BLKGETSIZE64: libc::c_ulong = 0x8004_1272;

#[derive(serde::Deserialize)]
struct Lsblk {
    blockdevices: Vec<Dev>,
}

#[derive(serde::Deserialize)]
struct Dev {
    name: Option<String>,
    /// Disque ou partition parente (`sda` pour `sda1`).
    pkname: Option<String>,
    path: Option<String>,
    size: Option<u64>,
    model: Option<String>,
    serial: Option<String>,
    vendor: Option<String>,
    tran: Option<String>,
    #[serde(default)]
    rm: bool,
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    mountpoints: Vec<Option<String>>,
    #[serde(default)]
    children: Vec<Dev>,
}

/// Tous les périphériques, que `lsblk` rende un arbre (`children`) ou une
/// liste à plat : sans la colonne NAME, `lsblk --json` met les partitions
/// au même niveau que leur disque, et leurs points de montage n'étaient
/// jamais vus (clé SecMet démarrée proposée comme cible, campagne de la
/// 0.6.8-rc1).
fn flatten(devs: Vec<Dev>, out: &mut Vec<Dev>) {
    for mut d in devs {
        let children = std::mem::take(&mut d.children);
        out.push(d);
        flatten(children, out);
    }
}

/// Points de montage de `disk` et de tout ce qui en descend (partitions,
/// volumes chiffrés, LVM…), retrouvés par la chaîne des parents.
fn mounts_under(disk: &str, all: &[Dev]) -> Vec<String> {
    let parent = |n: &str| {
        all.iter()
            .find(|d| d.name.as_deref() == Some(n))
            .and_then(|d| d.pkname.clone())
    };
    let mut out = Vec::new();
    for d in all {
        let Some(mut cur) = d.name.clone() else {
            continue;
        };
        // Garde contre une boucle : la profondeur réelle est de 3 ou 4.
        for _ in 0..16 {
            if cur == disk {
                out.extend(d.mountpoints.iter().flatten().cloned());
                break;
            }
            match parent(&cur) {
                Some(p) => cur = p,
                None => break,
            }
        }
    }
    out
}

/// `/dev/mmcblkN` portant une carte SD (et non une eMMC soudée).
fn is_sd_card(path: &str) -> bool {
    let Some(name) = path
        .strip_prefix("/dev/")
        .filter(|n| n.starts_with("mmcblk"))
    else {
        return false;
    };
    std::fs::read_to_string(format!("/sys/block/{name}/device/type"))
        .is_ok_and(|t| t.trim() == "SD")
}

/// Supprime les copies d'exécutable laissées par une interface qui n'a pas
/// pu faire le ménage (plantage) : dossiers `secmet-key-writer-<pid>-…`
/// dont le processus n'existe plus.
fn remove_stale_copies(base: &Path) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = name
            .strip_prefix("secmet-key-writer-")
            .and_then(|r| r.split('-').next())
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let mine = e.metadata().is_ok_and(|m| {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: lecture d'un identifiant, sans effet de bord.
            m.is_dir() && m.uid() == unsafe { libc::getuid() }
        });
        if mine && !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Disques entiers vus par `lsblk`, avec les points de montage de leurs
/// partitions. Le filtrage (amovible, taille) est fait par [`Disk`].
pub fn list_disks() -> Result<Vec<Disk>, String> {
    let out = Command::new("lsblk")
        .args([
            "--json",
            "--bytes",
            "-o",
            "NAME,PKNAME,PATH,SIZE,MODEL,SERIAL,VENDOR,TRAN,RM,TYPE,MOUNTPOINTS",
        ])
        .output()
        .map_err(|e| format!("lsblk introuvable ({e}) : paquet util-linux requis"))?;
    if !out.status.success() {
        return Err(format!(
            "lsblk a échoué : {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let parsed: Lsblk = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("sortie de lsblk illisible : {e}"))?;
    Ok(disks_from(parsed.blockdevices))
}

fn disks_from(devs: Vec<Dev>) -> Vec<Disk> {
    let mut all = Vec::new();
    flatten(devs, &mut all);
    let mut disks = Vec::new();
    for d in &all {
        if d.kind.as_deref() != Some("disk") {
            continue;
        }
        let Some(path) = d.path.clone() else { continue };
        let mounts = match d.name.as_deref() {
            Some(n) => mounts_under(n, &all),
            None => d.mountpoints.iter().flatten().cloned().collect(),
        };
        let clean = |s: &Option<String>| {
            s.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let vendor = clean(&d.vendor).filter(|v| v != "ATA");
        let model = clean(&d.model).unwrap_or_else(|| "Disque".to_string());
        let name = match vendor {
            Some(v) if !model.to_lowercase().starts_with(&v.to_lowercase()) => {
                format!("{v} {model}")
            }
            _ => model,
        };
        let sd = is_sd_card(&path);
        disks.push(Disk {
            path,
            name,
            serial: clean(&d.serial),
            size: d.size.unwrap_or(0),
            // Pas `hotplug` : des ports SATA internes le portent (AHCI),
            // un disque interne secondaire serait proposé (audit de
            // sécurité du 2026-12-07, M2) ; Windows l'ignore aussi.
            // Carte SD dans un lecteur interne (mmc) : le noyau ne pose
            // pas RM ; reconnue à son type, l'eMMC soudée (`MMC`) exclue.
            removable: d.rm || d.tran.as_deref() == Some("usb") || sd,
            transport: clean(&d.tran),
            mounted: mounts,
        });
    }
    disks
}

/// Démonte toutes les partitions du disque (lecture de `/proc/mounts`).
pub fn unmount_partitions(device: &str) -> io::Result<Vec<String>> {
    let mounts = std::fs::read_to_string("/proc/mounts")?;
    let mut done = Vec::new();
    // Les plus profonds d'abord (montages imbriqués).
    let mut targets: Vec<(String, String)> = mounts
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let src = it.next()?;
            let dst = it.next()?;
            (src == device || src.starts_with(&format!("{device}p")) || {
                src.starts_with(device)
                    && src[device.len()..].chars().all(|c| c.is_ascii_digit())
                    && src.len() > device.len()
            })
            .then(|| (src.to_string(), dst.to_string()))
        })
        .collect();
    targets.sort_by_key(|a| std::cmp::Reverse(a.1.len()));
    // Refus avant tout démontage : sinon la partition de données et
    // l'export de la clé démarrée étaient démontés avant l'échec sur
    // /run/live/medium (campagne de la 0.6.8-rc1).
    if let Some((src, dst)) = targets
        .iter()
        .find(|(_, d)| crate::disks::is_system_mount(&unescape_mount(d)))
    {
        return Err(io::Error::other(format!(
            "{src} porte le système en cours ({}) : refusé",
            unescape_mount(dst)
        )));
    }
    for (src, dst) in targets {
        let path = unescape_mount(&dst);
        let c = CString::new(path.clone())
            .map_err(|_| io::Error::other("point de montage invalide"))?;
        // SAFETY: appel système sur une chaîne C valide ; aucun pointeur conservé.
        let rc = unsafe { libc::umount(c.as_ptr()) };
        if rc != 0 {
            let e = io::Error::last_os_error();
            return Err(io::Error::new(
                e.kind(),
                format!("démontage de {src} ({path}) impossible : {e}"),
            ));
        }
        done.push(path);
    }
    Ok(done)
}

fn unescape_mount(s: &str) -> String {
    // /proc/mounts encode espace, tabulation, \n, \\ en octal.
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let code: String = chars.by_ref().take(3).collect();
            if let Ok(v) = u8::from_str_radix(&code, 8) {
                out.push(v as char);
                continue;
            }
            out.push_str(&code);
        } else {
            out.push(c);
        }
    }
    out
}

/// Ouvre le disque en écriture exclusive (`EBUSY` si une partition est
/// encore montée ou utilisée) et directe (`O_DIRECT`) : chaque écriture
/// attend la clé, la progression est réelle, l'annulation reste possible
/// et le cache du noyau n'absorbe pas 11 Gio pour les rendre dans un
/// `fsync` final de plusieurs minutes. Tampons et tailles alignés sur
/// [`crate::worker::ALIGN`].
pub fn open_write(device: &str) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_EXCL | libc::O_CLOEXEC | libc::O_DIRECT)
        .open(device)
}

/// Ouvre le disque en lecture pour la relecture de contrôle.
pub fn open_read(device: &str) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC)
        .open(device)
}

/// Taille du disque en octets (`BLKGETSIZE64`).
pub fn device_size(f: &File) -> io::Result<u64> {
    let mut size: u64 = 0;
    // SAFETY: ioctl BLKGETSIZE64 écrit un u64 à l'adresse fournie, valide.
    let rc = unsafe { libc::ioctl(f.as_raw_fd(), BLKGETSIZE64, &mut size as *mut u64) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(size)
}

/// Vide et invalide le cache des blocs du disque : la relecture qui suit
/// vient de la clé, pas de la mémoire.
pub fn drop_caches(f: &File) -> io::Result<()> {
    // SAFETY: ioctl sans argument sur un descripteur valide.
    let rc = unsafe { libc::ioctl(f.as_raw_fd(), BLKFLSBUF, 0) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Demande au noyau de relire la table de partitions.
pub fn reread_partitions(f: &File) -> io::Result<()> {
    // SAFETY: ioctl sans argument sur un descripteur valide.
    let rc = unsafe { libc::ioctl(f.as_raw_fd(), BLKRRPART, 0) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Vrai si le processus est déjà root.
pub fn is_privileged() -> bool {
    // SAFETY: lecture d'un identifiant, sans effet de bord.
    unsafe { libc::geteuid() == 0 }
}

/// Commande qui lance ce programme en `--worker` avec les droits
/// nécessaires. Depuis une AppImage, root ne peut pas lire le montage FUSE
/// de l'utilisateur : l'exécutable est d'abord copié dans un dossier neuf,
/// privé (0700, créé pour l'occasion, jamais réutilisé) ; l'appelant
/// supprime ce dossier après usage.
///
/// Limite connue (audit de sécurité du 2026-12-07, M1, option A retenue) :
/// un programme malveillant du même compte peut encore remplacer cette
/// copie avant que l'administrateur ne saisisse son mot de passe. Il ne
/// peut plus, en revanche, faire écrire une image non signée : le
/// processus root revérifie lui-même la signature de la release.
pub fn elevated_worker(device: &str, image: &Path) -> io::Result<(Command, Option<PathBuf>)> {
    let exe = std::env::current_exe()?;
    let (program, temp) = if std::env::var_os("APPIMAGE").is_some() {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        remove_stale_copies(&base);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or_default();
        let dir = base.join(format!(
            "secmet-key-writer-{}-{nanos:08x}",
            std::process::id()
        ));
        // `create` et non `create_dir_all` : un dossier déjà là (posé par
        // un autre) fait échouer, au lieu d'être réutilisé.
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let copy = dir.join("secmet-key-writer");
        if let Err(e) = std::fs::copy(&exe, &copy).and_then(|_| {
            std::fs::set_permissions(&copy, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        }) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        (copy, Some(dir))
    } else {
        (exe, None)
    };
    let mut cmd = if is_privileged() {
        Command::new(&program)
    } else {
        let mut c = Command::new("pkexec");
        c.arg(&program);
        c
    };
    cmd.arg("--worker").arg(device).arg(image);
    Ok((cmd, temp))
}

/// Message quand `pkexec` refuse ou manque.
pub fn elevation_hint(code: Option<i32>) -> String {
    match code {
        Some(126) => "autorisation refusée (dialogue annulé)".to_string(),
        Some(127) => "pkexec n'a pas pu lancer le programme (PolicyKit absent ?)".to_string(),
        Some(c) => format!("le processus d'écriture s'est arrêté (code {c})"),
        None => "le processus d'écriture a été tué".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Vec<Disk> {
        let l: Lsblk = serde_json::from_str(json).unwrap();
        disks_from(l.blockdevices)
    }

    // Sortie réelle de `lsblk --json` sans colonne NAME : liste à plat.
    const FLAT: &str = r#"{"blockdevices":[
      {"name":"sdb","pkname":null,"path":"/dev/sdb","size":15376318464,"model":"STORE N GO","serial":"071391EAA77AF028","vendor":"Verbatim","tran":"usb","rm":true,"type":"disk","mountpoints":[null]},
      {"name":"sdb1","pkname":"sdb","path":"/dev/sdb1","size":7000000000,"model":null,"serial":null,"vendor":null,"tran":null,"rm":true,"type":"part","mountpoints":["/run/live/medium"]},
      {"name":"sdb3","pkname":"sdb","path":"/dev/sdb3","size":1000000000,"model":null,"serial":null,"vendor":null,"tran":null,"rm":true,"type":"part","mountpoints":["/media/secmet-data"]},
      {"name":"sdc","pkname":null,"path":"/dev/sdc","size":16000000000,"model":"Cle","serial":"X","vendor":null,"tran":"usb","rm":true,"type":"disk","mountpoints":[null]}
    ]}"#;

    // Même chose en arbre (colonne NAME présente), avec un volume chiffré.
    const TREE: &str = r#"{"blockdevices":[
      {"name":"sdb","pkname":null,"path":"/dev/sdb","size":15376318464,"model":"STORE N GO","serial":"S","vendor":"Verbatim","tran":"usb","rm":true,"type":"disk","mountpoints":[null],
       "children":[{"name":"sdb1","pkname":"sdb","path":"/dev/sdb1","size":1,"rm":true,"type":"part","mountpoints":[null],
         "children":[{"name":"luks","pkname":"sdb1","path":"/dev/mapper/luks","size":1,"rm":false,"type":"crypt","mountpoints":["/"]}]}]},
      {"name":"sdc","pkname":null,"path":"/dev/sdc","size":16000000000,"model":"Cle","serial":"X","vendor":null,"tran":"usb","rm":true,"type":"disk","mountpoints":[null]}
    ]}"#;

    #[test]
    fn flat_output_keeps_partition_mounts() {
        let d = parse(FLAT);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].mounted, ["/run/live/medium", "/media/secmet-data"]);
        assert!(d[0].refusal(0).is_some());
        assert!(d[1].mounted.is_empty());
        assert!(d[1].refusal(0).is_none());
    }

    #[test]
    fn tree_output_keeps_nested_mounts() {
        let d = parse(TREE);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].mounted, ["/"]);
        assert!(d[0].refusal(0).is_some());
        assert!(d[1].refusal(0).is_none());
    }
}
