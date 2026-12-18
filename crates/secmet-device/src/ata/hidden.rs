//! Zones cachées d'un disque ATA : Host Protected Area (HPA, ACS-2),
//! Device Configuration Overlay (DCO, ACS-2) et, sur les disques récents
//! qui n'ont plus ni l'un ni l'autre, Accessible Max Address (ACS-3 §4.5,
//! capacité native lue par GET NATIVE MAX ADDRESS EXT).
//!
//! Un HPA réduit l'adresse maximale vue par l'hôte (SET MAX ADDRESS) ; la
//! capacité native se lit par READ NATIVE MAX ADDRESS. Un DCO réduit en
//! plus la capacité native elle-même ; la capacité d'usine se lit par
//! DEVICE CONFIGURATION IDENTIFY. Une écriture hôte n'atteint aucune de
//! ces zones, et une commande firmware ne les couvre pas toujours.

use crate::{require, DecodeError};

/// Taille de DEVICE CONFIGURATION IDENTIFY.
pub const DCO_SIZE: usize = 512;

/// DEVICE CONFIGURATION IDENTIFY, champ utile : capacité d'usine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DcoIdentify {
    /// Mot 0 : révision de la structure.
    pub revision: u16,
    /// Mots 3..6 : dernière LBA d'usine + 1, en secteurs.
    pub factory_sectors: u64,
}

/// Décode DEVICE CONFIGURATION IDENTIFY, mot d'intégrité vérifié quand il
/// est présent (signature A5h dans le mot 255).
pub fn decode_dco(data: &[u8]) -> Result<DcoIdentify, DecodeError> {
    require(data, DCO_SIZE, "DEVICE CONFIGURATION IDENTIFY").map_err(|e| match e {
        crate::DeviceError::Decode(d) => d,
        _ => DecodeError::Invalid {
            structure: "DEVICE CONFIGURATION IDENTIFY",
            reason: "tampon invalide",
        },
    })?;
    let word = |i: usize| u16::from_le_bytes([data[2 * i], data[2 * i + 1]]);
    if data[510] == 0xa5 && data[..DCO_SIZE].iter().fold(0u8, |s, b| s.wrapping_add(*b)) != 0 {
        return Err(DecodeError::Checksum("DEVICE CONFIGURATION IDENTIFY"));
    }
    let max_lba = (0..4).fold(0u64, |acc, i| acc | (u64::from(word(3 + i)) << (16 * i)));
    if max_lba == 0 || max_lba >= 1 << 48 {
        return Err(DecodeError::Invalid {
            structure: "DEVICE CONFIGURATION IDENTIFY",
            reason: "adresse maximale d'usine invalide (mots 3-6)",
        });
    }
    Ok(DcoIdentify {
        revision: word(0),
        factory_sectors: max_lba + 1,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn dco(max_lba: u64, signed: bool) -> Vec<u8> {
        let mut words = [0u16; 256];
        words[0] = 0x0002;
        for i in 0..4 {
            words[3 + i] = (max_lba >> (16 * i)) as u16;
        }
        let mut data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        if signed {
            data[510] = 0xa5;
            let sum = data.iter().fold(0u8, |s, b| s.wrapping_add(*b));
            data[511] = 0u8.wrapping_sub(sum);
        }
        data
    }

    #[test]
    fn factory_capacity_is_max_lba_plus_one() {
        // Hitachi HTS723232A7A364 du banc : 625142448 secteurs.
        let d = decode_dco(&dco(625_142_447, true)).unwrap();
        assert_eq!(d.factory_sectors, 625_142_448);
        assert_eq!(d.revision, 2);
        assert_eq!(
            decode_dco(&dco(312_581_807, false))
                .unwrap()
                .factory_sectors,
            312_581_808
        );
    }

    #[test]
    fn bad_checksum_and_empty_fields_are_refused() {
        let mut data = dco(1000, true);
        data[20] ^= 1;
        assert!(decode_dco(&data).is_err());
        assert!(decode_dco(&dco(0, true)).is_err());
        assert!(decode_dco(&[0u8; 10]).is_err());
    }
}
