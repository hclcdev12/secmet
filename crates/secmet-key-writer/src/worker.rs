//! Processus privilégié d'écriture (`--worker <disque> <image>`).
//!
//! Il ne fait confiance à rien de ce que lui transmet l'interface, qui
//! tourne sans privilège (audit de sécurité du 2026-12-07, M1) : la
//! première ligne de son entrée standard ([`Job`]) porte `SHA256SUMS` et sa
//! signature, qu'il revérifie avec les clés de version intégrées pour en
//! tirer l'empreinte attendue de l'image, ainsi que la série et la taille
//! de la clé choisie, qu'il confronte au disque ouvert (L11) ; il refuse
//! aussi un disque interne ou qui porte le système (M2, L12).
//!
//! Il décompresse l'image en flux en calculant au passage l'empreinte du
//! fichier lu, qui doit être l'empreinte signée : un fichier remplacé
//! entre la vérification et l'écriture est signalé, sans lecture
//! supplémentaire, et la clé est alors rendue non démarrable (tables de
//! partitions effacées, L10). Il l'écrit sur le disque ouvert en
//! exclusif, synchronise, vide le cache des blocs puis relit tout le
//! contenu écrit et compare les empreintes SHA-256. Chaque étape est
//! annoncée par une ligne JSON ([`Event`]) sur la sortie standard ; la
//! fermeture de l'entrée standard (ou la ligne `cancel`) interrompt le
//! travail entre deux blocs.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use xz_native::{DecoderOptions, XzReader};

use crate::platform;

/// Taille des blocs écrits.
pub const CHUNK: usize = 4 << 20;
/// Alignement des tampons et des tailles d'écriture directe (multiple de
/// tout secteur logique, 512 ou 4096).
pub const ALIGN: usize = 4096;

/// Tampon aligné sur [`ALIGN`] pour l'écriture directe.
struct AlignedBuf {
    raw: Vec<u8>,
    offset: usize,
}

impl AlignedBuf {
    fn new(len: usize) -> Self {
        let raw = vec![0u8; len + ALIGN];
        let offset = (ALIGN - (raw.as_ptr() as usize % ALIGN)) % ALIGN;
        AlignedBuf { raw, offset }
    }

    fn slice(&mut self) -> &mut [u8] {
        let end = self.raw.len() - ALIGN + self.offset;
        &mut self.raw[self.offset..end]
    }
}

/// Arrondit à un multiple de [`ALIGN`].
fn round_up(n: u64) -> u64 {
    n.div_ceil(ALIGN as u64) * ALIGN as u64
}

/// Étapes du travail, dans l'ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Démontage, ouverture exclusive, contrôle de taille.
    Prepare,
    /// Décompression et écriture.
    Write,
    /// `fsync` et vidage du cache.
    Flush,
    /// Relecture et comparaison des empreintes.
    Verify,
    /// Relecture de la table de partitions.
    Finish,
}

impl Phase {
    /// Libellé affiché.
    pub fn label(self) -> &'static str {
        match self {
            Phase::Prepare => "Préparation de la clé",
            Phase::Write => "Écriture",
            Phase::Flush => "Synchronisation",
            Phase::Verify => "Relecture et contrôle",
            Phase::Finish => "Finalisation",
        }
    }
}

/// Message du processus d'écriture vers l'interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// Début d'une étape ; `total` octets à traiter (0 si sans progression).
    Phase { phase: Phase, total: u64 },
    /// Avancement dans l'étape courante.
    Progress { done: u64 },
    /// Information pour le journal.
    Info { message: String },
    /// Travail terminé : empreinte des octets écrits et relus.
    Done { sha256: String, written: u64 },
    /// Échec ; le processus se termine ensuite.
    Error { message: String },
}

fn emit(ev: &Event) {
    if let Ok(line) = serde_json::to_string(ev) {
        let out = std::io::stdout();
        let mut l = out.lock();
        let _ = writeln!(l, "{line}");
        let _ = l.flush();
    }
}

fn info(message: impl Into<String>) {
    emit(&Event::Info {
        message: message.into(),
    });
}

/// Ce que l'interface transmet au processus d'écriture, en première ligne
/// JSON de son entrée standard. Rien n'y est cru sur parole : `sums` et
/// `sig` sont revérifiés, `serial` et `size` confrontés au disque.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    /// `SHA256SUMS` de la release.
    pub sums: String,
    /// `SHA256SUMS.sig`.
    pub sig: String,
    /// Série de la clé choisie (`None` si le système n'en donne pas).
    pub serial: Option<String>,
    /// Taille de la clé choisie, en octets.
    pub size: u64,
}

/// Lit la première ligne de l'entrée standard : le [`Job`].
fn read_job() -> Result<Job, String> {
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| format!("lecture de la demande d'écriture : {e}"))?;
    serde_json::from_str(line.trim()).map_err(|e| format!("demande d'écriture illisible : {e}"))
}

/// Surveille l'entrée standard : fermée ou `cancel` → annulation.
fn watch_stdin(cancel: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(l) if l.trim() == "cancel" => break,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        cancel.store(true, Ordering::Relaxed);
    });
}

/// Lecteur qui calcule l'empreinte SHA-256 de tout ce qu'il lit.
struct Hashing<R> {
    inner: R,
    hasher: Sha256,
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }
}

/// Lit `reader` jusqu'au bout (fin du fichier après le flux xz) et rend
/// l'empreinte de tout le fichier, en hexadécimal.
fn finish_digest<R: Read>(mut reader: BufReader<Hashing<R>>) -> std::io::Result<String> {
    std::io::copy(&mut reader, &mut std::io::sink())?;
    Ok(secmet_attest::hex(&reader.into_inner().hasher.finalize()))
}

/// Point d'entrée de `--worker`.
pub fn run(device: &str, image: &str) -> ExitCode {
    let job = match read_job() {
        Ok(j) => j,
        Err(message) => {
            emit(&Event::Error { message });
            return ExitCode::FAILURE;
        }
    };
    let cancel = Arc::new(AtomicBool::new(false));
    watch_stdin(cancel.clone());
    match work(device, Path::new(image), &job, &cancel) {
        Ok((sha256, written)) => {
            emit(&Event::Done { sha256, written });
            ExitCode::SUCCESS
        }
        Err(message) => {
            emit(&Event::Error { message });
            ExitCode::FAILURE
        }
    }
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// Écrit la zone de secours de la GPT (entrées puis en-tête, jusqu'au
/// dernier secteur) depuis un tampon aligné, puis revient au début.
fn write_tail(dev: &mut File, p: &crate::gpt::Plan) -> std::io::Result<()> {
    let mut aligned = AlignedBuf::new(p.tail.len());
    let buf = aligned.slice();
    buf.copy_from_slice(&p.tail);
    dev.seek(SeekFrom::Start(p.tail_lba * crate::gpt::SECTOR))?;
    dev.write_all(buf)?;
    dev.seek(SeekFrom::Start(0))?;
    Ok(())
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("écriture annulée : la clé est incomplète, recommencer".to_string())
    } else {
        Ok(())
    }
}

/// Vrai si la cible est un fichier ordinaire (essais sans disque : les
/// ioctl de bloc sont alors remplacés ou ignorés).
fn is_regular_file(device: &str) -> bool {
    // Chemins de périphérique Windows : jamais des fichiers, quoi qu'en
    // dise `metadata`.
    if device.starts_with(r"\\.\") || device.starts_with(r"\\?\") {
        return false;
    }
    std::fs::metadata(device)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

/// Le disque `device`, tel que le système le décrit maintenant, est-il
/// celui choisi dans l'interface (série, taille) et peut-il recevoir
/// l'image ?
fn check_target(device: &str, job: &Job, needed: u64) -> Result<(), String> {
    let disks = crate::disks::list()?;
    let disk = disks
        .iter()
        .find(|d| d.path == device)
        .ok_or_else(|| format!("{device} a disparu : la clé a été débranchée"))?;
    if disk.serial != job.serial || disk.size != job.size {
        return Err(format!(
            "{device} n'est plus la clé choisie (série {}, {} au lieu de série {}, {}) : \
             clé échangée ? Recommencer le choix de la clé",
            disk.serial.as_deref().unwrap_or("?"),
            crate::fmt_size_decimal(disk.size),
            job.serial.as_deref().unwrap_or("?"),
            crate::fmt_size_decimal(job.size)
        ));
    }
    if let Some(why) = disk.refusal(needed) {
        return Err(format!("{device} refusé : {why}"));
    }
    Ok(())
}

/// Rend la clé non démarrable : zéros sur le premier et le dernier Mio
/// (MBR protecteur, GPT principale et de secours). Après une image
/// remplacée en cours de route, une clé qui démarrerait porterait un
/// contenu non vérifié (audit de sécurité du 2026-12-07, L10).
fn wipe_tables(dev: &mut File, size: u64) -> std::io::Result<()> {
    const SPAN: u64 = 1 << 20;
    // Secteur logique : la fin du disque (en-tête GPT de secours au dernier
    // LBA) est atteinte même si la taille n'est pas multiple de 4096.
    const SECTOR: u64 = crate::gpt::SECTOR;
    let mut aligned = AlignedBuf::new(SPAN as usize + SECTOR as usize);
    let buf = aligned.slice();
    buf.fill(0);
    let mut starts = vec![0];
    if size >= 2 * SPAN {
        starts.push((size - SPAN) / SECTOR * SECTOR);
    }
    for start in starts {
        // Début : le premier Mio ; fin : jusqu'au dernier secteur.
        let cap = if start == 0 { SPAN } else { SPAN + SECTOR };
        let len = ((size - start) / SECTOR * SECTOR).min(cap) as usize;
        dev.seek(SeekFrom::Start(start))?;
        dev.write_all(&buf[..len])?;
    }
    dev.sync_all()
}

/// Ouvre l'image à écrire. Sous Windows, sans partage en écriture : le
/// processus élevé lit un fichier que tout programme du compte peut
/// modifier sur place, ces écritures sont refusées pendant la lecture.
fn open_image(image: &Path) -> std::io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(image)
    }
    #[cfg(not(windows))]
    {
        File::open(image)
    }
}

fn work(
    device: &str,
    image: &Path,
    job: &Job,
    cancel: &AtomicBool,
) -> Result<(String, u64), String> {
    // Empreinte attendue, tirée de SHA256SUMS signé, revérifié ici.
    let (key_id, expected_sha256) = crate::image::expected_sha256(image, &job.sums, &job.sig)?;
    info(format!(
        "{} : SHA256SUMS signé par la clé de version {key_id}, empreinte attendue {expected_sha256}",
        image
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    let file_target = is_regular_file(device);
    if file_target && platform::is_privileged() {
        // Cible fichier : essais sans privilège seulement. Avec les droits
        // root, elle écraserait n'importe quel gros fichier du système.
        return Err(format!(
            "{device} n'est pas un disque : refusé avec les droits d'administrateur"
        ));
    }
    if !file_target && !platform::is_privileged() {
        return Err("droits insuffisants pour écrire sur le disque".to_string());
    }
    emit(&Event::Phase {
        phase: Phase::Prepare,
        total: 0,
    });
    let info_img = crate::image::inspect(image)?;
    let total = info_img.uncompressed_size;
    info(format!(
        "image {} : {} à écrire ({} blocs xz)",
        image.display(),
        crate::fmt_size(total),
        info_img.blocks
    ));
    if !file_target {
        // Avant de démonter quoi que ce soit : la clé choisie, admissible.
        check_target(device, job, total)?;
    }
    let unmounted = platform::unmount_partitions(device).map_err(|e| e.to_string())?;
    for m in &unmounted {
        info(format!("démonté : {m}"));
    }
    let mut dev = platform::open_write(device)
        .map_err(|e| format!("ouverture exclusive de {device} impossible : {e}"))?;
    let size = if file_target {
        dev.metadata().map(|m| m.len()).map_err(|e| e.to_string())?
    } else {
        platform::device_size(&dev).map_err(|e| format!("taille de {device} : {e}"))?
    };
    if !file_target {
        // Disque ouvert en exclusif : c'est toujours la clé choisie (série
        // et taille, vues comme l'interface les voit).
        check_target(device, job, total)?;
    }
    if size < round_up(total) {
        return Err(format!(
            "{device} fait {} : l'image en demande {}",
            crate::fmt_size(size),
            crate::fmt_size(total)
        ));
    }
    info(format!("{device} : {}", crate::fmt_size(size)));
    check_cancel(cancel)?;

    emit(&Event::Phase {
        phase: Phase::Write,
        total,
    });
    // Décompression dans un fil producteur, écriture dans celui-ci : la
    // clé n'attend jamais le décodeur, et réciproquement. Trois blocs
    // d'avance au plus (12 Mio).
    let src = open_image(image).map_err(|e| format!("{} : {e}", image.display()))?;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Vec<u8>, String>>(3);
    let producer_cancel = Arc::new(AtomicBool::new(false));
    let producer_flag = producer_cancel.clone();
    let producer = std::thread::spawn(move || {
        // Blocs xz indépendants (xz -T0 à la création) : décodage
        // parallèle, un fil par processeur, sortie identique au décodage
        // séquentiel.
        let mut opts = DecoderOptions::default();
        opts.threads = 0;
        // Empreinte du fichier compressé calculée pendant cette lecture,
        // la seule : le fichier n'est pas rouvert entre les deux.
        let hashing = Hashing {
            inner: src,
            hasher: Sha256::new(),
        };
        let mut xz = XzReader::with_options(BufReader::with_capacity(1 << 20, hashing), opts);
        loop {
            if producer_flag.load(Ordering::Relaxed) {
                return None;
            }
            let mut chunk = vec![0u8; CHUNK];
            match read_full(&mut xz, &mut chunk) {
                Ok(0) => {
                    return match finish_digest(xz.into_inner()) {
                        Ok(d) => Some(d),
                        Err(e) => {
                            let _ = tx.send(Err(format!("lecture de l'image : {e}")));
                            None
                        }
                    }
                }
                Ok(n) => {
                    chunk.truncate(n);
                    if tx.send(Ok(chunk)).is_err() {
                        return None;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(format!("décompression : {e}")));
                    return None;
                }
            }
        }
    });
    let mut aligned = AlignedBuf::new(CHUNK);
    let buf = aligned.slice();
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut gpt_plan: Option<crate::gpt::Plan> = None;
    // Vrai dès qu'une écriture sur la clé a été tentée.
    let mut touched = false;
    let outcome = loop {
        if let Err(e) = check_cancel(cancel) {
            break Err(e);
        }
        let chunk = match rx.recv() {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => break Err(e),
            Err(_) => break Ok(()),
        };
        let n = chunk.len();
        if written + n as u64 > total {
            break Err("l'image décompressée dépasse la taille annoncée par son index".to_string());
        }
        hasher.update(&chunk);
        // Tampon aligné pour l'écriture directe ; dernier bloc complété de
        // zéros jusqu'à l'alignement, zéros qui ne comptent ni dans
        // l'empreinte ni dans la relecture.
        let padded = round_up(n as u64) as usize;
        buf[..n].copy_from_slice(&chunk);
        buf[n..padded].fill(0);
        if written == 0 {
            // GPT complétée au bout du disque (voir `gpt`) : la copie de
            // secours part avant le premier bloc, puis le début corrigé
            // (secteurs 0 et 1, entrées avec les attributs Windows) part
            // avec lui.
            match crate::gpt::plan(&chunk, size) {
                Ok(Some(p)) => {
                    touched = true;
                    if let Err(e) = write_tail(&mut dev, &p) {
                        break Err(format!("GPT de secours sur {device} : {e}"));
                    }
                    buf[..p.head.len()].copy_from_slice(&p.head);
                    gpt_plan = Some(p);
                }
                Ok(None) => {}
                Err(e) => break Err(format!("GPT de l'image : {e}")),
            }
        }
        touched = true;
        if let Err(e) = dev.write_all(&buf[..padded]) {
            break Err(format!(
                "écriture sur {device} après {} : {e}",
                crate::fmt_size(written)
            ));
        }
        written += n as u64;
        emit(&Event::Progress { done: written });
    };
    producer_cancel.store(true, Ordering::Relaxed);
    drop(rx);
    let source_digest = producer.join().ok().flatten();
    // L'empreinte du fichier lu d'abord, la taille ensuite : une image
    // échangée qui se décode trop court ou trop long est une image
    // modifiée, pas seulement tronquée.
    let checked = outcome.and_then(|()| match source_digest {
        Some(d) if d == expected_sha256 => {
            if written == total {
                Ok(())
            } else {
                Err(format!(
                    "image tronquée : {} décompressés, {} attendus",
                    crate::fmt_size(written),
                    crate::fmt_size(total)
                ))
            }
        }
        Some(_) => Err(
            "l'image a été modifiée depuis sa vérification : la clé écrite n'est pas sûre"
                .to_string(),
        ),
        None => Err("empreinte de l'image écrite non calculée".to_string()),
    });
    if let Err(e) = checked {
        // Quelque chose est déjà sur la clé (table de partitions, premiers
        // blocs) sans que l'image soit prouvée intacte : la clé ne doit pas
        // démarrer (audit de sécurité du 2026-12-07, L10), quel que soit
        // l'échec, annulation comprise.
        if !touched {
            return Err(e);
        }
        let wiped = match wipe_tables(&mut dev, size) {
            Ok(()) => "clé rendue non démarrable",
            Err(_) => "clé à effacer avant tout usage (effacement des tables impossible)",
        };
        return Err(format!("{e} ; {wiped}, recommencer"));
    }
    let expected = secmet_attest::hex(&hasher.finalize());

    emit(&Event::Phase {
        phase: Phase::Flush,
        total: 0,
    });
    dev.sync_all()
        .map_err(|e| format!("synchronisation de {device} : {e}"))?;
    if !file_target {
        platform::drop_caches(&dev).map_err(|e| format!("vidage du cache de {device} : {e}"))?;
    }
    drop(dev);
    check_cancel(cancel)?;

    emit(&Event::Phase {
        phase: Phase::Verify,
        total,
    });
    let mut rd = platform::open_read(device).map_err(|e| format!("relecture de {device} : {e}"))?;
    let mut hasher = Sha256::new();
    let mut read = 0u64;
    while read < total {
        check_cancel(cancel)?;
        let want = ((total - read) as usize).min(CHUNK);
        // Lecture de taille alignée (lecture directe sous Windows ; le
        // disque fait au moins `round_up(total)`) ; seuls `want` octets
        // comptent.
        let ask = round_up(want as u64) as usize;
        let n = read_full(&mut rd, &mut buf[..ask])
            .map_err(|e| format!("relecture de {device} : {e}"))?;
        if n < want {
            return Err(format!(
                "relecture interrompue à {}",
                crate::fmt_size(read + n as u64)
            ));
        }
        if read == 0 {
            if let Some(p) = &gpt_plan {
                // Début complété (secteurs 0 et 1, entrées) : comparé tel
                // quel, puis remplacé par celui de l'image pour l'empreinte.
                if buf[..p.head.len()] != p.head[..] {
                    return Err(
                        "la relecture de la table de partitions ne correspond pas à ce qui a été écrit"
                            .to_string(),
                    );
                }
                buf[..p.pristine_head.len()].copy_from_slice(&p.pristine_head);
            }
        }
        hasher.update(&buf[..want]);
        read += want as u64;
        emit(&Event::Progress { done: read });
    }
    let actual = secmet_attest::hex(&hasher.finalize());
    if actual != expected {
        return Err(
            "la relecture ne correspond pas à ce qui a été écrit : clé défectueuse ou débranchée"
                .to_string(),
        );
    }
    if let Some(p) = &gpt_plan {
        rd.seek(SeekFrom::Start(p.tail_lba * crate::gpt::SECTOR))
            .map_err(|e| format!("relecture de {device} : {e}"))?;
        let n = read_full(&mut rd, &mut buf[..p.tail.len()])
            .map_err(|e| format!("relecture de la GPT de secours sur {device} : {e}"))?;
        if n < p.tail.len() || buf[..p.tail.len()] != p.tail[..] {
            return Err(
                "la relecture de la GPT de secours ne correspond pas à ce qui a été écrit"
                    .to_string(),
            );
        }
        info(&p.message);
    }

    emit(&Event::Phase {
        phase: Phase::Finish,
        total: 0,
    });
    if !file_target {
        match platform::reread_partitions(&rd) {
            Ok(()) => info("table de partitions relue par le système"),
            Err(e) => info(format!(
                "table de partitions non relue ({e}) : rebrancher la clé"
            )),
        }
    }
    Ok((actual, written))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Audit de sécurité du 2026-12-07, L10 : premier et dernier Mio à zéro.
    #[test]
    fn wiping_clears_both_partition_tables() {
        let path = std::env::temp_dir().join(format!("secmet-wipe-{}", std::process::id()));
        let size = 8u64 << 20;
        std::fs::write(&path, vec![0xAAu8; size as usize]).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        wipe_tables(&mut f, size).unwrap();
        let data = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(data[..1 << 20].iter().all(|&b| b == 0));
        assert!(data[data.len() - (1 << 20)..].iter().all(|&b| b == 0));
        assert!(data[(1 << 20)..(2 << 20)].iter().all(|&b| b == 0xAA));
        // Taille multiple de 512 mais pas de 4096 : le dernier secteur aussi.
        let size = (8u64 << 20) + 512;
        std::fs::write(&path, vec![0xAAu8; size as usize]).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        wipe_tables(&mut f, size).unwrap();
        let data = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(data[data.len() - (1 << 20)..].iter().all(|&b| b == 0));
    }

    #[test]
    fn digest_covers_the_whole_file_even_when_partly_consumed() {
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let mut reader = BufReader::with_capacity(
            4096,
            Hashing {
                inner: &data[..],
                hasher: Sha256::new(),
            },
        );
        // Le décodeur s'arrête avant la fin (index et pied du flux xz).
        let mut head = vec![0u8; 10_000];
        reader.read_exact(&mut head).unwrap();
        let digest = finish_digest(reader).unwrap();
        assert_eq!(digest, secmet_attest::hex(&Sha256::digest(&data)));
    }
}
