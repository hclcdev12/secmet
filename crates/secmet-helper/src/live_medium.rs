//! Clé live : rebranchement après une veille qui a déconnecté la clé.
//!
//! Certains portables coupent l'USB pendant la veille du dégel (constaté le
//! 2026-11-23 sur HP EliteBook Folio 1020 G1) : au réveil, la clé revient
//! sous un autre nom (`sdb` → `sdc`). Le système lu sur la clé
//! (`filesystem.squashfs` derrière un périphérique loop) pointe alors vers
//! un périphérique disparu, `/run/live/medium` reste monté dessus, et les
//! partitions de données et d'export sont démontées par systemd.
//!
//! `secmet-helper key-watch` (service `secmet-key-watch`), veilleur résident
//! qui regarde chaque seconde `mountinfo` et sysfs (rien sur la clé) :
//! 1. média live sur un périphérique disparu, et partition système revenue
//!    avec le PARTUUID relevé au démarrage (`/run/secmet/`, voir
//!    `secmet-key-watch-prepare`) : démonte paresseusement l'ancien
//!    `/run/live/medium`, y monte la partition revenue en lecture seule,
//!    puis rebranche chaque loop dessus (`LOOP_CHANGE_FD`, même fichier,
//!    même taille) ;
//! 2. partition de données démontée et revenue avec son PARTUUID (et
//!    `by-label/SECMET-DATA` qui la désigne bien, jamais une autre clé) :
//!    `systemctl start /media/secmet-data /media/secmet-export`.
//!
//! Binaire, chargeur et bibliothèques sont copiés en mémoire au démarrage :
//! au réveil, rien n'est lisible sur la clé perdue, pas même `systemd-executor`
//! (un service lancé à ce moment échoue ; constaté en VM, cache vidé), d'où
//! un veilleur déjà en marche plutôt qu'une règle udev.

use std::ffi::CString;
use std::fs::{self, File};
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use secmet_device::protection::{parse_mountinfo, DevNum, MountEntry};
use secmet_device::sys;
use secmet_device::sysfs::SysfsPaths;

use crate::error::{HelperError, Result};

/// Point de montage du média live (live-boot).
pub const MEDIUM: &str = "/run/live/medium";
/// PARTUUID de la partition système, relevé au démarrage.
pub const SYSTEM_PARTUUID: &str = "/run/secmet/system.partuuid";
/// PARTUUID de la partition de données, relevé au démarrage.
pub const DATA_PARTUUID: &str = "/run/secmet/data.partuuid";
/// Identité matérielle (USB : `idVendor:idProduct:serial`) du disque de
/// la clé démarrée, relevée au démarrage du veilleur. Toutes les clés écrites
/// depuis une même image portent les mêmes GUID de partition (audit de
/// sécurité du 2026-12-07, M3) : elle départage deux clés SecMet branchées.
pub const BOOT_DISK_ID: &str = "/run/secmet/boot-disk.id";
/// Période du veilleur.
const PERIOD: Duration = Duration::from_secs(1);
/// Point de montage des données de la clé.
pub const DATA: &str = "/media/secmet-data";

/// Issue d'un rebranchement.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Pas de média live monté depuis un périphérique bloc (copie en mémoire,
    /// poste hors clé) : rien à rebrancher.
    NoBlockMedium,
    /// Le média est toujours là.
    Present,
    /// Média rebranché sur `device` ; loops rebranchés.
    Reattached {
        /// Partition revenue.
        device: PathBuf,
        /// Loops rebranchés (`loop0`…).
        loops: Vec<String>,
    },
}

/// Entrée de `mountinfo` du média live, s'il est monté depuis un
/// périphérique bloc.
pub fn medium_entry(mounts: &[MountEntry]) -> Option<&MountEntry> {
    mounts
        .iter()
        .rev()
        .find(|m| m.mount_point == MEDIUM && m.dev.major != 0)
}

/// Le périphérique `dev` existe-t-il encore (`/sys/dev/block/M:m`) ?
pub fn device_exists(sys_root: &Path, dev: DevNum) -> bool {
    sys_root.join("dev/block").join(dev.to_string()).exists()
}

/// Média live monté sur un périphérique disparu (clé perdue pendant la
/// veille) : sa source, pour les messages.
pub fn lost_medium(paths: &SysfsPaths) -> Option<String> {
    let text = fs::read_to_string(paths.proc.join("self/mountinfo")).ok()?;
    let mounts = parse_mountinfo(&text).ok()?;
    let entry = medium_entry(&mounts)?;
    (!device_exists(&paths.sys, entry.dev)).then(|| format!("{} ({})", entry.source, entry.dev))
}

/// Loops dont le fichier est sous `prefix/` : (nom, chemin relatif).
pub fn loops_under(sys_root: &Path, prefix: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(sys_root.join("block")) else {
        return found;
    };
    let prefix = format!("{}/", prefix.trim_end_matches('/'));
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("loop") {
            continue;
        }
        let Ok(backing) = fs::read_to_string(entry.path().join("loop/backing_file")) else {
            continue;
        };
        if let Some(relative) = backing.trim_end().strip_prefix(&prefix) {
            found.push((name, relative.to_string()));
        }
    }
    found.sort();
    found
}

fn read_partuuid(file: &str) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    let id = text.trim();
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
        .then(|| id.to_ascii_lowercase())
}

/// GUID de partition GPT (16 octets, champs 1 à 3 petit-boutistes) au
/// format des PARTUUID (`3ac20b7a-b3b8-4f46-810f-d45ce6182d99`).
pub fn guid_text(raw: &[u8]) -> Option<String> {
    let b: &[u8; 16] = raw.get(..16)?.try_into().ok()?;
    Some(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    ))
}

/// Numéro (1, 2…) de la partition `id` dans une table GPT : `read(lba,
/// count)` lit `count` blocs logiques à partir de `lba`.
pub fn gpt_partition_number(
    mut read: impl FnMut(u64, u64) -> Option<Vec<u8>>,
    id: &str,
) -> Option<u32> {
    let header = read(1, 1)?;
    if header.get(..8)? != b"EFI PART" {
        return None;
    }
    let u64_at = |o: usize| Some(u64::from_le_bytes(header.get(o..o + 8)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(header.get(o..o + 4)?.try_into().ok()?));
    let entries_lba = u64_at(72)?;
    let count = u32_at(80)?.min(256);
    let size = usize::try_from(u32_at(84)?).ok()?;
    if !(128..=4096).contains(&size) {
        return None;
    }
    let block = header.len();
    let total = usize::try_from(count).ok()? * size;
    let blocks = u64::try_from(total.div_ceil(block)).ok()?;
    let table = read(entries_lba, blocks)?;
    (0..count).find_map(|n| {
        let at = usize::try_from(n).ok()? * size;
        let entry = table.get(at..at + size)?;
        (guid_text(entry.get(16..32)?)? == id).then_some(n + 1)
    })
}

/// Partitions de PARTUUID `id`, cherchées en lisant la table GPT de chaque
/// disque (`/dev/<disque>`, nœuds du noyau) : rien ne dépend de udev, qui
/// au réveil lance des programmes restés sur la clé perdue. Plusieurs
/// résultats : plusieurs clés SecMet écrites depuis la même image.
pub fn find_partitions(paths: &SysfsPaths, id: &str) -> Vec<PathBuf> {
    use std::io::{Read, Seek, SeekFrom};
    let mut found = Vec::new();
    let Ok(disks) = fs::read_dir(paths.sys.join("block")) else {
        return found;
    };
    for disk in disks.flatten() {
        let name = disk.file_name().to_string_lossy().into_owned();
        if name.starts_with("loop") || name.starts_with("zram") || name.starts_with("ram") {
            continue;
        }
        let block = fs::read_to_string(disk.path().join("queue/logical_block_size"))
            .ok()
            .and_then(|t| t.trim().parse::<u64>().ok())
            .filter(|b| *b >= 512)
            .unwrap_or(512);
        let Ok(mut file) = File::open(paths.dev.join(&name)) else {
            continue;
        };
        let read = |lba: u64, count: u64| {
            let mut buf = vec![0u8; usize::try_from(block.checked_mul(count)?).ok()?];
            file.seek(SeekFrom::Start(lba.checked_mul(block)?)).ok()?;
            file.read_exact(&mut buf).ok()?;
            Some(buf)
        };
        let Some(number) = gpt_partition_number(read, id) else {
            continue;
        };
        let Ok(parts) = fs::read_dir(disk.path()) else {
            continue;
        };
        for part in parts.flatten() {
            let partition = fs::read_to_string(part.path().join("partition")).ok();
            if partition.as_deref().map(str::trim) == Some(&number.to_string()) {
                found.push(paths.dev.join(part.file_name()));
            }
        }
    }
    found.sort();
    found
}

/// Identité matérielle du disque `disk` (`sdb`) : `idVendor:idProduct:serial`
/// du périphérique USB qui le porte, si ce périphérique a un numéro de
/// série. Jamais celle d'un concentrateur ou du contrôleur : la remontée
/// s'arrête au premier ancêtre qui a un `idVendor`.
pub fn disk_hardware_id(sys_root: &Path, disk: &str) -> Option<String> {
    let real = fs::canonicalize(sys_root.join("block").join(disk)).ok()?;
    let usb = real.ancestors().find(|a| a.join("idVendor").is_file())?;
    let field = |name: &str| {
        fs::read_to_string(usb.join(name))
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    };
    Some(format!(
        "{}:{}:{}",
        field("idVendor")?,
        field("idProduct")?,
        field("serial")?
    ))
}

/// Choix parmi les partitions de même PARTUUID : seulement celles de la clé
/// démarrée quand son identité matérielle est connue ; sans elle, une seule
/// partition est acceptée. Plusieurs restantes : refus, plutôt que de
/// rebrancher le système ou les données sur une autre clé SecMet.
pub fn choose_partition(
    paths: &SysfsPaths,
    candidates: Vec<PathBuf>,
    boot_id: Option<&str>,
) -> std::result::Result<PathBuf, String> {
    let kept: Vec<PathBuf> = match boot_id {
        Some(want) => candidates
            .into_iter()
            .filter(|c| {
                disk_of(paths, c)
                    .and_then(|d| disk_hardware_id(&paths.sys, &d))
                    .as_deref()
                    == Some(want)
            })
            .collect(),
        None => candidates,
    };
    match kept.len() {
        0 => Err("non revenue".to_string()),
        1 => kept
            .into_iter()
            .next()
            .ok_or_else(|| "non revenue".to_string()),
        n => Err(format!(
            "portée par {n} clés SecMet branchées, impossible de reconnaître la clé démarrée : \
             rebranchement refusé (débrancher l'autre clé)"
        )),
    }
}

fn read_boot_id() -> Option<String> {
    fs::read_to_string(BOOT_DISK_ID)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// Relève l'identité matérielle du disque de la clé démarrée (média live
/// présent), une seule fois : un veilleur relancé après la perte de la clé
/// garde la valeur du démarrage.
fn record_boot_id(paths: &SysfsPaths) {
    if fs::metadata(BOOT_DISK_ID).is_ok() {
        return;
    }
    let Some(mounts) = fs::read_to_string(paths.proc.join("self/mountinfo"))
        .ok()
        .and_then(|text| parse_mountinfo(&text).ok())
    else {
        return;
    };
    let Some(entry) = medium_entry(&mounts) else {
        return;
    };
    if !device_exists(&paths.sys, entry.dev) {
        return;
    }
    let id =
        disk_of(paths, Path::new(&entry.source)).and_then(|d| disk_hardware_id(&paths.sys, &d));
    match id {
        Some(id) => {
            if fs::write(BOOT_DISK_ID, format!("{id}\n")).is_ok() {
                log(&format!("clé démarrée : {id}"));
            }
        }
        None => log("clé démarrée sans numéro de série USB : une seule clé SecMet reconnue au rebranchement"),
    }
}

fn cstring(text: &str) -> Result<CString> {
    CString::new(text).map_err(|_| HelperError::Refused(format!("chemin invalide : {text:?}")))
}

/// Rebranche le média live si sa clé est revenue sous un autre nom.
pub fn reattach(paths: &SysfsPaths) -> Result<Outcome> {
    let mountinfo = paths.proc.join("self/mountinfo");
    let text = fs::read_to_string(&mountinfo)
        .map_err(|e| HelperError::io(mountinfo.display().to_string(), e))?;
    let mounts = parse_mountinfo(&text)?;
    let Some(entry) = medium_entry(&mounts) else {
        return Ok(Outcome::NoBlockMedium);
    };
    if device_exists(&paths.sys, entry.dev) {
        return Ok(Outcome::Present);
    }
    let id = read_partuuid(SYSTEM_PARTUUID).ok_or_else(|| {
        HelperError::Refused(format!(
            "{SYSTEM_PARTUUID} absent : clé démarrée non identifiée"
        ))
    })?;
    let device = choose_partition(
        paths,
        find_partitions(paths, &id),
        read_boot_id().as_deref(),
    )
    .map_err(|e| HelperError::Refused(format!("partition système {id} {e}")))?;

    // Relevés avant le démontage : le chemin des loops change ensuite.
    let loops = loops_under(&paths.sys, MEDIUM);
    let target = cstring(MEDIUM)?;
    sys::umount_detach(&target).map_err(|e| HelperError::io(format!("umount {MEDIUM}"), e))?;
    sys::mount_read_only(
        &cstring(&device.to_string_lossy())?,
        &target,
        &cstring(&entry.fs_type)?,
        &cstring(if entry.fs_type == "vfat" {
            "utf8,shortname=mixed"
        } else {
            ""
        })?,
    )
    .map_err(|e| HelperError::io(format!("mount {} {MEDIUM}", device.display()), e))?;

    let mut done = Vec::new();
    for (name, relative) in loops {
        let loop_path = paths.dev.join(&name);
        let file_path = Path::new(MEDIUM).join(&relative);
        let loop_dev = File::open(&loop_path)
            .map_err(|e| HelperError::io(loop_path.display().to_string(), e))?;
        let file = File::open(&file_path)
            .map_err(|e| HelperError::io(file_path.display().to_string(), e))?;
        sys::loop_change_fd(loop_dev.as_fd(), file.as_fd())
            .map_err(|e| HelperError::io(format!("LOOP_CHANGE_FD {name}"), e))?;
        done.push(name);
    }
    Ok(Outcome::Reattached {
        device,
        loops: done,
    })
}

/// `by-label/SECMET-DATA` (le `LABEL=` de fstab) désigne-t-il bien
/// `ours` ? Sinon une autre clé SecMet branchée recevrait les certificats.
fn label_is(paths: &SysfsPaths, ours: &Path) -> bool {
    fs::canonicalize(paths.dev.join("disk/by-label/SECMET-DATA")).is_ok_and(|label| label == ours)
}

/// Disque qui porte la partition `device` (`/dev/sdc3` → `sdc`), lu dans
/// sysfs (`class/block/<nom>` pointe sous le disque).
fn disk_of(paths: &SysfsPaths, device: &Path) -> Option<String> {
    let name = device.file_name()?.to_str()?;
    let link = fs::read_link(paths.sys.join("class/block").join(name)).ok()?;
    let parent = link.parent()?.file_name()?.to_str()?;
    Some(if parent == "block" { name } else { parent }.to_string())
}

/// `by-label/SECMET-EXP` désigne-t-il une partition du même disque que les
/// données `ours` ? Sinon c'est l'export d'une autre clé SecMet branchée,
/// qui ne doit pas recevoir les livrables (audit du 2026-12-01).
fn export_beside(paths: &SysfsPaths, ours: &Path) -> bool {
    let Ok(export) = fs::canonicalize(paths.dev.join("disk/by-label/SECMET-EXP")) else {
        return false;
    };
    match (disk_of(paths, &export), disk_of(paths, ours)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Message au journal du service et au journal du noyau (lisible sur la
/// console même quand plus rien n'est lisible sur la clé).
fn log(message: &str) {
    use std::io::Write;
    eprintln!("key-watch : {message}");
    // Un seul write() : chaque écriture dans /dev/kmsg est un message du
    // noyau ; writeln! en fait plusieurs (lignes vides au journal).
    if let Ok(mut kmsg) = fs::OpenOptions::new().write(true).open("/dev/kmsg") {
        let _ = kmsg.write_all(format!("<5>secmet-key-watch: {message}\n").as_bytes());
    }
}

/// Point de montage de l'export de la clé.
pub const EXPORT: &str = "/media/secmet-export";

/// Montages de la clé restés sur un périphérique disparu : systemd n'a pas
/// pu les démonter (son `umount` est lancé par `systemd-executor`, sur la
/// clé perdue). Démontés ici, paresseusement.
fn drop_stale_mounts(paths: &SysfsPaths) {
    let Some(mounts) = fs::read_to_string(paths.proc.join("self/mountinfo"))
        .ok()
        .and_then(|text| parse_mountinfo(&text).ok())
    else {
        return;
    };
    for mount in mounts.iter().rev() {
        let ours = mount.mount_point == DATA || mount.mount_point == EXPORT;
        if ours && mount.dev.major != 0 && !device_exists(&paths.sys, mount.dev) {
            let result = cstring(&mount.mount_point).and_then(|target| {
                sys::umount_detach(&target)
                    .map_err(|e| HelperError::io(format!("umount {}", mount.mount_point), e))
            });
            match result {
                Ok(()) => log(&format!(
                    "{} démonté ({} disparu)",
                    mount.mount_point, mount.source
                )),
                Err(e) => log(&e.to_string()),
            }
        }
    }
}

/// Les données de la clé sont-elles montées (sur un périphérique présent) ?
fn data_mounted(paths: &SysfsPaths) -> bool {
    fs::read_to_string(paths.proc.join("self/mountinfo"))
        .ok()
        .and_then(|text| parse_mountinfo(&text).ok())
        .is_some_and(|mounts| {
            mounts
                .iter()
                .any(|m| m.mount_point == DATA && device_exists(&paths.sys, m.dev))
        })
}

fn run(program: &str, args: &[&str]) -> bool {
    match std::process::Command::new(program).args(args).status() {
        Ok(status) if status.success() => true,
        Ok(status) => {
            log(&format!("{program} {}: {status}", args.join(" ")));
            false
        }
        Err(e) => {
            log(&format!("{program} : {e}"));
            false
        }
    }
}

/// Remonte données et export si la partition de données revenue est la
/// nôtre : udev rejoue d'abord ses règles (au retour de la clé, il n'a pas
/// pu créer les liens `by-label`, ses programmes étant sur la clé perdue).
/// Vrai si les données sont remontées ; faux pour une nouvelle tentative.
fn remount_data(paths: &SysfsPaths, data: &Path, last_attempt: bool) -> bool {
    // Pas de `trigger --settle` : il attend un événement de chaque
    // périphérique déclenché, et les chemins NVMe multichemin cachés
    // (`nvme0c0n1`) n'en émettent jamais ; le veilleur restait bloqué pour
    // toujours, données jamais remontées (campagne de la 0.6.8-rc1).
    // `settle` borné attend la file d'udev, au plus 10 s.
    let _ = run(
        "/usr/bin/udevadm",
        &["trigger", "--action=add", "--subsystem-match=block"],
    );
    let _ = run("/usr/bin/udevadm", &["settle", "--timeout=10"]);
    if !label_is(paths, data) {
        if last_attempt {
            log(&format!(
                "SECMET-DATA ne désigne pas {} : données non remontées",
                data.display()
            ));
        }
        return false;
    }
    if !export_beside(paths, data) {
        // Données seules : l'export de cette clé n'est pas (encore)
        // désigné par son étiquette, une autre clé SecMet la porte peut-être.
        let done = run("/usr/bin/systemctl", &["start", DATA]);
        if done {
            log(
                "données remontées ; SECMET-EXP n'est pas sur la clé démarrée : export non remonté",
            );
        }
        return done;
    }
    let done = run("/usr/bin/systemctl", &["start", DATA, EXPORT]);
    if done {
        log("données et export remontés");
    }
    done
}

/// Nouvelles tentatives de remontage (udev, juste après le rebranchement,
/// n'a pas toujours recréé les liens `by-label` : constaté en VM).
const DATA_RETRIES: u32 = 12;
const DATA_RETRY_EVERY: Duration = Duration::from_secs(5);
/// Relecture des tables GPT une fois les tentatives épuisées.
const EXHAUSTED_RESCAN: Duration = Duration::from_secs(30);

/// `secmet-helper key-watch` : veilleur résident (ne rend jamais la main).
pub fn main() -> i32 {
    let paths = SysfsPaths::default();
    let data_id = read_partuuid(DATA_PARTUUID);
    // (partition, dernière tentative, tentatives) : une partition revenue est
    // retentée toutes les 5 s, 12 fois au plus, puis seulement si elle change.
    let mut data_try: Option<(PathBuf, std::time::Instant, u32)> = None;
    let mut last_error = String::new();
    let mut last_data_error = String::new();
    log("surveillance de la clé");
    record_boot_id(&paths);
    loop {
        match reattach(&paths) {
            Ok(Outcome::Reattached { device, loops }) => log(&format!(
                "système rebranché sur {} ({})",
                device.display(),
                loops.join(", ")
            )),
            Ok(_) => last_error.clear(),
            Err(e) => {
                let text = e.to_string();
                if text != last_error {
                    log(&text);
                    last_error = text;
                }
            }
        }
        drop_stale_mounts(&paths);
        // Tentatives épuisées : la table GPT des disques n'est plus relue
        // qu'une fois par 30 s (un disque ouvert ici chaque seconde gênerait
        // le contrôle des détenteurs d'un effacement).
        let exhausted = matches!(
            &data_try,
            Some((_, at, n)) if *n >= DATA_RETRIES && at.elapsed() < EXHAUSTED_RESCAN
        );
        if data_mounted(&paths) {
            data_try = None;
            // Incident clos : le même refus sera journalisé au suivant.
            last_data_error.clear();
        } else if !exhausted {
            let chosen = data_id.as_deref().map(|id| {
                choose_partition(
                    &paths,
                    find_partitions(&paths, id),
                    read_boot_id().as_deref(),
                )
            });
            if let Some(Err(e)) = &chosen {
                if e != "non revenue" {
                    if *e != last_data_error {
                        log(&format!("partition de données {e}"));
                        last_data_error = e.clone();
                    }
                    // Refus (plusieurs clés) : tables GPT relues une fois
                    // par 30 s seulement, comme après les tentatives
                    // épuisées (pas d'ouverture des disques chaque seconde
                    // pendant un effacement).
                    data_try = Some((PathBuf::new(), std::time::Instant::now(), DATA_RETRIES));
                }
            }
            if let Some(Ok(data)) = chosen {
                let attempts = match &data_try {
                    Some((device, _, _)) if *device != data => 0,
                    Some((_, _, n)) => *n,
                    None => 0,
                };
                let wait_over = match &data_try {
                    Some((device, at, _)) if *device == data => at.elapsed() >= DATA_RETRY_EVERY,
                    _ => true,
                };
                if attempts >= DATA_RETRIES {
                    // Relue après 30 s, même partition : pas de nouvelle tentative.
                    data_try = Some((data, std::time::Instant::now(), attempts));
                } else if wait_over {
                    let done = remount_data(&paths, &data, attempts + 1 == DATA_RETRIES);
                    data_try = Some((
                        data,
                        std::time::Instant::now(),
                        if done { DATA_RETRIES } else { attempts + 1 },
                    ));
                }
            }
        }
        thread::sleep(PERIOD);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    const MOUNTINFO: &str = "\
26 1 0:24 / / rw - overlay overlay rw
30 26 8:17 / /run/live/medium ro,noatime - vfat /dev/sdb1 ro
31 26 7:0 / /run/live/rootfs/filesystem.squashfs ro - squashfs /dev/loop0 ro
40 26 0:27 / /run/live/overlay rw - tmpfs tmpfs rw
";

    #[test]
    fn medium_entry_finds_the_block_backed_live_medium_only() {
        let mounts = parse_mountinfo(MOUNTINFO).unwrap();
        let entry = medium_entry(&mounts).unwrap();
        assert_eq!(entry.source, "/dev/sdb1");
        assert_eq!(entry.dev.to_string(), "8:17");
        // Copie en mémoire : le média est un tmpfs, rien à rebrancher.
        let toram = parse_mountinfo("30 26 0:27 / /run/live/medium rw - tmpfs tmpfs rw\n").unwrap();
        assert!(medium_entry(&toram).is_none());
        assert!(medium_entry(&[]).is_none());
    }

    #[test]
    fn device_existence_and_loops_are_read_from_sysfs() {
        let tmp = tempfile::tempdir().unwrap();
        let sys_root = tmp.path();
        fs::create_dir_all(sys_root.join("dev/block/8:33")).unwrap();
        assert!(device_exists(sys_root, DevNum::parse("8:33").unwrap()));
        assert!(!device_exists(sys_root, DevNum::parse("8:17").unwrap()));
        for (name, backing) in [
            ("loop0", "/run/live/medium/live/filesystem.squashfs\n"),
            ("loop1", "/home/x.img\n"),
            ("loop2", "/run/live/mediumX/y\n"),
        ] {
            let dir = sys_root.join("block").join(name).join("loop");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("backing_file"), backing).unwrap();
        }
        fs::create_dir_all(sys_root.join("block/sda")).unwrap();
        assert_eq!(
            loops_under(sys_root, MEDIUM),
            vec![("loop0".to_string(), "live/filesystem.squashfs".to_string())]
        );
    }

    #[test]
    fn gpt_lookup_finds_the_partition_by_its_unique_guid() {
        // GUID 3ac20b7a-b3b8-4f46-810f-d45ce6182d99 en octets GPT.
        let guid = [
            0x7a, 0x0b, 0xc2, 0x3a, 0xb8, 0xb3, 0x46, 0x4f, 0x81, 0x0f, 0xd4, 0x5c, 0xe6, 0x18,
            0x2d, 0x99,
        ];
        assert_eq!(
            guid_text(&guid).unwrap(),
            "3ac20b7a-b3b8-4f46-810f-d45ce6182d99"
        );
        let mut disk = vec![0u8; 512 * 40];
        disk[512..520].copy_from_slice(b"EFI PART");
        disk[512 + 72..512 + 80].copy_from_slice(&2u64.to_le_bytes());
        disk[512 + 80..512 + 84].copy_from_slice(&128u32.to_le_bytes());
        disk[512 + 84..512 + 88].copy_from_slice(&128u32.to_le_bytes());
        // Troisième entrée.
        let at = 1024 + 2 * 128 + 16;
        disk[at..at + 16].copy_from_slice(&guid);
        let read = |lba: u64, count: u64| {
            let start = usize::try_from(lba * 512).ok()?;
            disk.get(start..start + usize::try_from(count * 512).ok()?)
                .map(<[u8]>::to_vec)
        };
        assert_eq!(
            gpt_partition_number(read, "3ac20b7a-b3b8-4f46-810f-d45ce6182d99"),
            Some(3)
        );
        assert_eq!(
            gpt_partition_number(read, "00000000-0000-0000-0000-000000000001"),
            None
        );
        assert_eq!(gpt_partition_number(|_, _| Some(vec![0u8; 512]), "x"), None);
    }

    /// sysfs simulé : deux clés USB (`sdb`, `sdc`) de même modèle, avec
    /// leur numéro de série (vide : pas de numéro), deux partitions chacune.
    fn two_keys(tmp: &Path, serials: [&str; 2]) -> SysfsPaths {
        let sys = tmp.join("sys");
        for (disk, serial, port) in [("sdb", serials[0], "1-1"), ("sdc", serials[1], "1-2")] {
            let usb = sys.join("devices/pci0000:00/0000:00:14.0/usb1").join(port);
            fs::create_dir_all(&usb).unwrap();
            fs::write(usb.join("idVendor"), "0781\n").unwrap();
            fs::write(usb.join("idProduct"), "5567\n").unwrap();
            if !serial.is_empty() {
                fs::write(usb.join("serial"), format!("{serial}\n")).unwrap();
            }
            let block = usb.join(format!("{port}:1.0/host6/target6:0:0/6:0:0:0/block/{disk}"));
            for n in 1..=2 {
                let part = block.join(format!("{disk}{n}"));
                fs::create_dir_all(&part).unwrap();
                fs::write(part.join("partition"), format!("{n}\n")).unwrap();
            }
            fs::create_dir_all(sys.join("block")).unwrap();
            fs::create_dir_all(sys.join("class/block")).unwrap();
            std::os::unix::fs::symlink(&block, sys.join("block").join(disk)).unwrap();
            for n in 1..=2 {
                std::os::unix::fs::symlink(
                    block.join(format!("{disk}{n}")),
                    sys.join("class/block").join(format!("{disk}{n}")),
                )
                .unwrap();
            }
        }
        // Le contrôleur a aussi un « serial » : il ne doit jamais servir.
        fs::write(
            sys.join("devices/pci0000:00/0000:00:14.0/usb1/serial"),
            "0000:00:14.0",
        )
        .unwrap();
        fs::write(
            sys.join("devices/pci0000:00/0000:00:14.0/usb1/idVendor"),
            "1d6b",
        )
        .unwrap();
        SysfsPaths {
            sys,
            proc: tmp.join("proc"),
            dev: PathBuf::from("/dev"),
        }
    }

    /// M3 : deux clés écrites depuis la même image portent les mêmes GUID ;
    /// seule celle qui a démarré est rebranchée, sinon refus.
    #[test]
    fn only_the_booted_key_is_reattached() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = two_keys(tmp.path(), ["AAA111", "BBB222"]);
        assert_eq!(
            disk_hardware_id(&paths.sys, "sdb").as_deref(),
            Some("0781:5567:AAA111")
        );
        let both = || vec![PathBuf::from("/dev/sdb2"), PathBuf::from("/dev/sdc2")];
        assert_eq!(
            choose_partition(&paths, both(), Some("0781:5567:BBB222")).unwrap(),
            PathBuf::from("/dev/sdc2")
        );
        // Sans identité relevée : deux candidates, refus.
        assert!(choose_partition(&paths, both(), None)
            .unwrap_err()
            .contains("2 clés"));
        // Seule l'autre clé est revenue : jamais prise pour la nôtre.
        assert_eq!(
            choose_partition(
                &paths,
                vec![PathBuf::from("/dev/sdb2")],
                Some("0781:5567:BBB222")
            )
            .unwrap_err(),
            "non revenue"
        );
        // Sans identité, une seule candidate : comportement d'avant.
        assert!(choose_partition(&paths, vec![PathBuf::from("/dev/sdb2")], None).is_ok());
    }

    /// Clés sans numéro de série USB : pas d'identité (jamais celle du
    /// contrôleur), donc refus dès que deux partitions correspondent.
    #[test]
    fn keys_without_a_serial_are_never_told_apart_by_the_controller() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = two_keys(tmp.path(), ["", ""]);
        assert_eq!(disk_hardware_id(&paths.sys, "sdb"), None);
        let both = vec![PathBuf::from("/dev/sdb2"), PathBuf::from("/dev/sdc2")];
        assert!(choose_partition(&paths, both, None).is_err());
    }

    #[test]
    fn the_export_is_remounted_only_from_the_data_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = SysfsPaths {
            sys: tmp.path().join("sys"),
            proc: tmp.path().join("proc"),
            dev: tmp.path().join("dev"),
        };
        let class = paths.sys.join("class/block");
        fs::create_dir_all(&class).unwrap();
        fs::create_dir_all(paths.dev.join("disk/by-label")).unwrap();
        for (disk, part) in [("sdb", "sdb2"), ("sdb", "sdb3"), ("sdc", "sdc3")] {
            std::os::unix::fs::symlink(
                format!("../../devices/pci0000:00/usb1/block/{disk}/{part}"),
                class.join(part),
            )
            .unwrap();
            fs::write(paths.dev.join(part), b"").unwrap();
        }
        let label = paths.dev.join("disk/by-label/SECMET-EXP");
        let data = paths.dev.join("sdb2");
        assert_eq!(disk_of(&paths, &data).as_deref(), Some("sdb"));
        // Étiquette sur l'export de l'autre clé : refusé.
        std::os::unix::fs::symlink(paths.dev.join("sdc3"), &label).unwrap();
        assert!(!export_beside(&paths, &data));
        // Sur celui de la clé démarrée : accepté.
        fs::remove_file(&label).unwrap();
        std::os::unix::fs::symlink(paths.dev.join("sdb3"), &label).unwrap();
        assert!(export_beside(&paths, &data));
        // Pas d'étiquette : refusé.
        fs::remove_file(&label).unwrap();
        assert!(!export_beside(&paths, &data));
    }

    #[test]
    fn lost_medium_reports_only_a_vanished_device() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = SysfsPaths {
            sys: tmp.path().join("sys"),
            proc: tmp.path().join("proc"),
            dev: tmp.path().join("dev"),
        };
        fs::create_dir_all(paths.proc.join("self")).unwrap();
        fs::write(paths.proc.join("self/mountinfo"), MOUNTINFO).unwrap();
        fs::create_dir_all(paths.sys.join("dev/block")).unwrap();
        assert_eq!(lost_medium(&paths).as_deref(), Some("/dev/sdb1 (8:17)"));
        fs::create_dir_all(paths.sys.join("dev/block/8:17")).unwrap();
        assert_eq!(lost_medium(&paths), None);
    }
}
