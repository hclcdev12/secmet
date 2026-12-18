//! `secmet-attest` — certificats d'effacement infalsifiables, sans Chromium.
//!
//! | Module        | Rôle                                                                 |
//! |---------------|----------------------------------------------------------------------|
//! | [`model`]     | Le contenu attesté : disque, méthode, catégorie NIST, validation     |
//! | [`canonical`] | JSON canonique (clés triées, compact) : ce qui est signé            |
//! | [`sign`]      | Clé Ed25519, enveloppe signée, vérification                         |
//! | [`base45`]    | Base45 (RFC 9285), l'alphabet du mode alphanumérique des QR codes   |
//! | [`qr`]        | `SM1:` + Base45(zlib(enveloppe)) et matrice de modules              |
//! | [`pdf`]       | Écrivain PDF minimal (polices standard) et mise en page du certificat |
//! | [`lang`]      | Langue de rédaction du PDF (français, anglais, allemand)             |
//! | [`legal`]     | Titulaire du droit d'auteur, licence, dépôt des sources (« À propos ») |
//! | [`keystore`]  | Clé de signature du poste, fichier `0600`, créée au premier usage     |
//! | [`export`]    | Du contenu au PDF + JSON signé sur disque, et vérification hors ligne |
//! | [`release`]   | Versions publiées : `SHA256SUMS` et `latest.json` signés (clé de version) |
//! | [`manifest`]  | Manifeste de lot signé : liste des certificats et empreintes (Annexe M) |
//! | [`consolidation`] | Regroupement de lots clôturés de plusieurs clés (non signé, phase 1) |
//! | [`layout`] | Rangement des livrables : `groupe/`, `certificats/`, `preuves/` |
//! | [`system_image`] | Auto-contrôle du système de la clé USB : `SYSTEM.sums` signé (clé de version) |
//!
//! Chaîne de confiance : la charge utile ([`model::Attestation`]) est
//! sérialisée en JSON canonique, préfixée d'un séparateur de domaine, puis
//! signée Ed25519 avec la clé du poste. L'enveloppe ([`sign::SignedAttestation`])
//! est écrite en JSON à côté du PDF et encodée dans le QR imprimé sur le PDF.
//! Un vérificateur hors ligne ([`sign::verify`], binaire `secmet-verify`)
//! n'a besoin que de la clé publique.

pub mod base45;
pub mod canonical;
pub mod consolidation;
pub mod export;
pub mod keystore;
pub mod lang;
pub mod layout;
pub mod legal;
pub mod manifest;
pub mod model;
pub mod pdf;
pub mod qr;
pub mod release;
pub mod sign;
pub mod system_image;

/// Erreurs de la crate.
#[derive(Debug, thiserror::Error)]
pub enum AttestError {
    /// Sérialisation JSON.
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// Signature invalide ou clé illisible.
    #[error("signature: {0}")]
    Signature(String),
    /// Texte Base45 ou QR malformé.
    #[error("encodage: {0}")]
    Encoding(String),
    /// QR impossible (charge trop grande).
    #[error("QR code: {0}")]
    Qr(String),
    /// Contenu refusé avant signature.
    #[error("contenu invalide: {0}")]
    Invalid(String),
    /// E/S (clé, fichiers exportés).
    #[error("{context}: {source}")]
    Io {
        /// Ce qui était tenté.
        context: String,
        /// Erreur d'origine.
        #[source]
        source: std::io::Error,
    },
}

impl AttestError {
    /// Attache un contexte à une erreur d'E/S.
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}

/// Résultat standard.
pub type Result<T> = std::result::Result<T, AttestError>;

/// `text` prêt à être affiché dans un terminal : tout caractère de
/// contrôle (retour à la ligne, séquence d'échappement, retour arrière…)
/// et tout caractère de mise en forme invisible (sens d'écriture, largeur
/// nulle) est remplacé par `?`.
///
/// Les champs libres d'un document signé (opérateur, date, modèle du
/// disque, identifiants) sont choisis par le signataire. Affichés bruts,
/// ils laissaient un faux certificat écrire ses propres lignes « clé : …
/// (de confiance) » et masquer les vraies (audit de sécurité du
/// 2026-12-15, point 4).
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            let invisible = matches!(
                c,
                '\u{00ad}'
                    | '\u{061c}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{2069}'
                    | '\u{feff}'
            );
            if c.is_control() || invisible {
                '?'
            } else {
                c
            }
        })
        .collect()
}

/// Hexadécimal minuscule.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Décode un hexadécimal de longueur paire.
pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// SHA-256 hexadécimal.
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(data))
}

/// SHA-256 hexadécimal d'un fichier, lu par blocs (squashfs de la clé,
/// image de plusieurs centaines de Mo : jamais en mémoire d'un coup).
pub fn sha256_file_hex(path: &std::path::Path) -> std::io::Result<String> {
    use sha2::Digest;
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn printable_neutralises_terminal_control_and_invisible_characters() {
        use super::printable;
        assert_eq!(
            printable("Jean Dupont · 2026-12-15 10:00"),
            "Jean Dupont · 2026-12-15 10:00"
        );
        assert_eq!(printable("Müller, Zoë — « ok »"), "Müller, Zoë — « ok »");
        // Fausse ligne de statut, effacement de ligne, retour chariot.
        assert_eq!(
            printable("x\nclé          : AB (de confiance)\r\u{1b}[2K\u{8}"),
            "x?clé          : AB (de confiance)??[2K?"
        );
        // Sens d'écriture inversé, largeur nulle, C1.
        assert_eq!(
            printable("a\u{202e}b\u{200b}c\u{9b}d\u{2028}e"),
            "a?b?c?d?e"
        );
    }

    #[test]
    fn streamed_file_digest_matches_sha256sum() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc");
        std::fs::write(&path, b"abc").unwrap();
        // sha256sum de « abc » (FIPS 180-2, exemple B.1).
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_file_hex(&path).unwrap(), expected);
        // Plus grand qu'un bloc de lecture : même résultat qu'en mémoire.
        let big: Vec<u8> = (0..(3 << 20) + 17).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &big).unwrap();
        assert_eq!(sha256_file_hex(&path).unwrap(), sha256_hex(&big));
    }
}
