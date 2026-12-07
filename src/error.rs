//! Erreurs typées (messages FR conservés pour l'UI).

use std::fmt;

/// Erreurs d'authentification / PolicyKit au démarrage.
#[derive(Debug, Clone)]
pub enum AuthError {
    PkexecMissing,
    PkexecNoSetuid { path: String },
}

impl fmt::Display for AuthError {
    /// Consigne pour l'administrateur du poste, dans la langue de l'interface :
    /// ce texte est affiché dans la fenêtre de refus au démarrage.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuthError::PkexecMissing => f.write_str(&crate::i18n::tr(PKEXEC_MISSING)),
            AuthError::PkexecNoSetuid { path } => {
                f.write_str(&crate::i18n::trf(PKEXEC_NO_SETUID, &[("path", path)]))
            }
        }
    }
}

pub(crate) const PKEXEC_MISSING: &str = "SecMet obtient les droits d'administration par PolicyKit (commande pkexec), et cette commande est absente de cet ordinateur.\n\nDemandez à l'administrateur de l'ordinateur d'installer le paquet pkexec :\nsudo apt install pkexec";

pub(crate) const PKEXEC_NO_SETUID: &str = "La commande pkexec ({path}) a perdu son bit setuid : PolicyKit ne peut plus accorder les droits d'administration, et SecMet en a besoin pour accéder aux disques.\n\nDemandez à l'administrateur de l'ordinateur de rétablir ce bit :\nsudo chmod u+s {path}\nou de réinstaller le paquet :\nsudo apt install --reinstall pkexec";

impl std::error::Error for AuthError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{tr_in, Lang};

    #[test]
    fn startup_refusals_are_translated_and_name_the_fix() {
        for key in [PKEXEC_MISSING, PKEXEC_NO_SETUID] {
            for lang in [Lang::En, Lang::De] {
                let text = tr_in(lang, key);
                assert_ne!(text, key, "{key} non traduit ({lang:?})");
                assert!(text.contains("sudo apt install"), "{text}");
                assert!(!text.contains("make "), "consigne de développeur : {text}");
            }
        }
        assert!(tr_in(Lang::En, PKEXEC_NO_SETUID).contains("sudo chmod u+s {path}"));
    }
}
