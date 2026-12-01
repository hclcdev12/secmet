//! Rangement des livrables remis au client (partition d'export de la clé,
//! dossier des certificats d'un poste) : trois dossiers par lot ou par
//! session, selon le type de fichier.
//!
//! ```text
//! L-20261130-NLHP/
//! ├── groupe/        PDF groupé (L-…-lot.pdf)
//! ├── certificats/   PDF uniques (SEC-…[_<série du portable>].pdf)
//! └── preuves/       JSON signés (certificats, lot, manifeste) et clé publique
//! ```
//!
//! Le manifeste et les attestations restent ensemble dans `preuves/` :
//! `secmet-verify --manifest preuves/L-…-manifest.json` vérifie le lot
//! comme avant. Les livrables d'avant ce rangement (tout à plat dans le
//! dossier du lot) restent lisibles partout ([`proofs_dir`]).

use std::path::{Path, PathBuf};

/// PDF groupé (un par lot ou par certificat groupé hors lot).
pub const GROUPED_DIR: &str = "groupe";
/// PDF uniques (une machine ou une session).
pub const CERTIFICATES_DIR: &str = "certificats";
/// JSON signés et clé publique.
pub const PROOFS_DIR: &str = "preuves";
/// Suffixe d'un PDF groupé (`L-…-lot.pdf`, `SEC-…-lot.pdf`).
pub const GROUPED_SUFFIX: &str = "-lot.pdf";

/// Sous-dossier d'un livrable, d'après son nom.
pub fn subdir_for(file_name: &str) -> &'static str {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(GROUPED_SUFFIX) {
        GROUPED_DIR
    } else if lower.ends_with(".pdf") {
        CERTIFICATES_DIR
    } else {
        PROOFS_DIR
    }
}

/// Chemin relatif d'un livrable dans le dossier du lot.
pub fn place(file_name: &str) -> PathBuf {
    Path::new(subdir_for(file_name)).join(file_name)
}

/// Dossier qui porte le manifeste et les JSON d'un lot livré : `preuves/`
/// s'il existe, sinon le dossier lui-même (livrables à plat d'avant ce
/// rangement).
pub fn proofs_dir(lot_dir: &Path) -> PathBuf {
    let proofs = lot_dir.join(PROOFS_DIR);
    if proofs.is_dir() {
        proofs
    } else {
        lot_dir.to_path_buf()
    }
}

/// Le dossier d'un lot livré quand on désigne un de ses sous-dossiers
/// (`preuves/`, `groupe/`, `certificats/`) ; sinon `dir` lui-même.
pub fn lot_root(dir: &Path) -> PathBuf {
    let is_part = dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| [GROUPED_DIR, CERTIFICATES_DIR, PROOFS_DIR].contains(&n));
    match dir.parent() {
        Some(parent) if is_part && parent.join(PROOFS_DIR).is_dir() => parent.to_path_buf(),
        _ => dir.to_path_buf(),
    }
}

/// `SEC-….pdf` → `SEC-…_<série>.pdf` : le numéro de série du portable
/// dans le nom du PDF unique, pour le retrouver sans l'ouvrir. Série vide
/// ou valeur d'usine ([`crate::consolidation::machine_serial`]) : nom
/// inchangé.
pub fn with_machine_serial(file_name: &str, machine_serial: &str) -> String {
    let Some(serial) = crate::consolidation::machine_serial(machine_serial) else {
        return file_name.to_string();
    };
    let safe: String = serial
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    // Un PDF groupé reste reconnaissable à son suffixe.
    if let Some(stem) = file_name.strip_suffix(GROUPED_SUFFIX) {
        return format!("{stem}_{safe}{GROUPED_SUFFIX}");
    }
    match file_name.strip_suffix(".pdf") {
        Some(stem) => format!("{stem}_{safe}.pdf"),
        None => file_name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn files_go_to_their_folder() {
        assert_eq!(subdir_for("L-20261130-NLHP-lot.pdf"), GROUPED_DIR);
        assert_eq!(subdir_for("SEC-20261130-M1RT-lot.pdf"), GROUPED_DIR);
        assert_eq!(subdir_for("SEC-20261130-M1RT.pdf"), CERTIFICATES_DIR);
        assert_eq!(subdir_for("SEC-20261130-M1RT_5CG123.pdf"), CERTIFICATES_DIR);
        for proof in [
            "SEC-20261130-M1RT-sda.json",
            "L-20261130-NLHP.json",
            "L-20261130-NLHP-manifest.json",
            "cle-publique-secmet-0e7d772d2bedda8d.pub",
        ] {
            assert_eq!(subdir_for(proof), PROOFS_DIR, "{proof}");
        }
        assert_eq!(
            place("SEC-1.pdf"),
            Path::new("certificats").join("SEC-1.pdf")
        );
    }

    #[test]
    fn machine_serial_goes_into_the_pdf_name() {
        assert_eq!(
            with_machine_serial("SEC-20261130-M1RT.pdf", " 5CG1234XYZ "),
            "SEC-20261130-M1RT_5CG1234XYZ.pdf"
        );
        assert_eq!(
            with_machine_serial("SEC-1.pdf", "PF/1 2"),
            "SEC-1_PF_1_2.pdf"
        );
        assert_eq!(
            with_machine_serial("SEC-1.pdf", "To Be Filled By O.E.M."),
            "SEC-1.pdf"
        );
        assert_eq!(with_machine_serial("SEC-1.pdf", ""), "SEC-1.pdf");
        let grouped = with_machine_serial("SEC-1-lot.pdf", "5CG1");
        assert_eq!(grouped, "SEC-1_5CG1-lot.pdf");
        assert_eq!(subdir_for(&grouped), GROUPED_DIR);
    }

    #[test]
    fn proofs_and_root_of_old_and_new_layouts() {
        let tmp = tempfile::tempdir().unwrap();
        let flat = tmp.path().join("L-A");
        std::fs::create_dir_all(&flat).unwrap();
        assert_eq!(proofs_dir(&flat), flat);
        let new = tmp.path().join("L-B");
        std::fs::create_dir_all(new.join(PROOFS_DIR)).unwrap();
        assert_eq!(proofs_dir(&new), new.join(PROOFS_DIR));
        assert_eq!(lot_root(&new.join(PROOFS_DIR)), new);
        assert_eq!(lot_root(&new), new);
        assert_eq!(lot_root(&flat), flat);
    }
}
