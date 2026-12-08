//! Vérification des mises à jour (Annexe N) : lecture de `latest.json`
//! signé sur le canal de publication, contrôle de la signature avec la clé
//! publique de version intégrée, comparaison avec la version installée.
//!
//! Le réseau n'est jamais bloquant : délai court, échec silencieux qui
//! laisse l'état précédent et un message. Aucune donnée n'est envoyée :
//! une requête HTTPS vers l'adresse du canal, une fois par jour au plus.
//! Ce module est pur (pas de GTK) ; le fil d'exécution et le point jaune
//! sont dans `ui::update_ui`.

use std::io::Read;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Utc};
use secmet_attest::release::{self, LatestRelease, SignedLatest};
use serde::{Deserialize, Serialize};

/// Clés publiques de version acceptées : liste unique, dans
/// `secmet-attest` (le helper root s'en sert aussi).
pub use secmet_attest::release::RELEASE_PUBLIC_KEYS;

/// [`RELEASE_PUBLIC_KEYS`] sous la forme attendue par `secmet-attest`.
pub fn trusted_release_keys() -> Vec<String> {
    RELEASE_PUBLIC_KEYS.iter().map(|k| k.to_string()).collect()
}
/// Adresse par défaut de `latest.json` : dernière release du dépôt du code
/// (depuis 0.3.5 ; l'ancien canal `secmet-releases` y renvoie par `moved_to`).
pub const DEFAULT_URL: &str =
    "https://github.com/hclcdev12/secmet/releases/latest/download/latest.json";
/// Variable d'environnement remplaçant l'adresse du canal.
pub const URL_ENV: &str = "SECMET_UPDATE_URL";
/// Version installée.
pub const INSTALLED_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Intervalle minimal entre deux vérifications automatiques.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 3600);
/// Délai réseau total d'une vérification.
/// Délai total d'une vérification (deux hôtes : la page GitHub puis le
/// serveur de fichiers, chacun avec son délai de connexion).
const TIMEOUT: Duration = Duration::from_secs(20);
/// Délai de connexion par adresse. Sans lui, ureq partage le délai total
/// entre les adresses résolues : sur un réseau qui annonce une route IPv6
/// sans connectivité réelle, les adresses IPv6 épuisaient le délai avant
/// l'essai IPv4 (« Network Error », EliteBook 850 G3, 3 novembre 2026).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Taille maximale acceptée pour `latest.json`.
const MAX_BODY: u64 = 64 * 1024;
/// Fichier d'état.
const STATE_FILE: &str = "update-state.json";

/// État persistant de la vérification (`update-state.json` dans le dossier
/// de configuration).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateState {
    /// Dernière vérification tentée (réussie ou non).
    #[serde(default)]
    pub checked_at: Option<DateTime<Utc>>,
    /// Dernier `latest.json` valide (signature vérifiée).
    #[serde(default)]
    pub latest: Option<SignedLatest>,
    /// Erreur de la dernière vérification, sinon `None`.
    #[serde(default)]
    pub error: Option<String>,
    /// Nouvelle adresse du canal annoncée (signée) par `latest.json`.
    #[serde(default)]
    pub moved_to: Option<String>,
    /// Dernier `latest.json` valide qui annonçait un déménagement du canal :
    /// le nouveau canal ne le répète pas, et sans lui la vérification
    /// suivante revenait à l'ancienne adresse (audit de logique du
    /// 2026-12-08, L7). Revérifié à chaque lecture, comme `latest`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<SignedLatest>,
}

impl UpdateState {
    /// Version plus récente que celle installée, si connue.
    pub fn available(&self) -> Option<&LatestRelease> {
        self.latest
            .as_ref()
            .map(|signed| &signed.payload)
            .filter(|latest| release::is_newer(&latest.version, INSTALLED_VERSION))
    }

    /// Une vérification automatique est-elle due ? Jamais vérifié, plus de
    /// [`CHECK_INTERVAL`] écoulé, ou horloge revenue en arrière.
    pub fn is_due(&self, now: DateTime<Utc>) -> bool {
        match self.checked_at {
            None => true,
            Some(then) => {
                let elapsed = (now - then).num_seconds();
                elapsed < 0
                    || u64::try_from(elapsed).unwrap_or(u64::MAX) >= CHECK_INTERVAL.as_secs()
            }
        }
    }
}

/// Adresse consultée : variable d'environnement (`http://` toléré, pour les
/// essais sur un serveur local), puis réglage `update_url`, puis
/// déménagement annoncé par le canal, puis adresse par défaut ; `https://`
/// obligatoire pour tout ce qui vient d'un fichier.
pub fn url() -> String {
    if let Ok(url) = std::env::var(URL_ENV) {
        if url.starts_with("https://") || url.starts_with("http://") {
            return url;
        }
    }
    if let Some(url) = crate::settings::load().update_url {
        if url.starts_with("https://") {
            return url;
        }
    }
    if let Some(url) = load_state().moved_to {
        if url.starts_with("https://") {
            return url;
        }
    }
    DEFAULT_URL.to_string()
}

/// Chemin du fichier d'état.
pub fn state_path() -> Option<PathBuf> {
    Some(crate::paths::config_file(STATE_FILE))
}

/// État enregistré ; vide si absent ou illisible. Le `latest.json`
/// enregistré est revérifié à chaque lecture (audit de sécurité du
/// 2026-12-07, L13) : il désigne la version proposée, ses adresses, et le
/// `latest.json` recopié sur la clé.
pub fn load_state() -> UpdateState {
    let state: UpdateState = state_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    verified_state(state, &trusted_release_keys())
}

/// Ne garde de `state` que ce qui est signé : un `latest.json` dont la
/// signature ou la clé ne passent plus est oublié, et l'adresse de
/// déménagement du canal est celle de ce `latest.json` vérifié, jamais une
/// valeur du fichier.
fn verified_state(mut state: UpdateState, trusted: &[String]) -> UpdateState {
    let valid = |signed: &SignedLatest| {
        release::verify_latest(signed, trusted).is_ok_and(|verified| verified.trusted)
    };
    state.latest = state.latest.filter(valid);
    state.moved = state
        .moved
        .filter(|signed| valid(signed) && signed.payload.moved_to.is_some());
    // Déménagement annoncé par le dernier latest.json, sinon par celui qui
    // l'a annoncé auparavant.
    state.moved_to = [&state.latest, &state.moved]
        .into_iter()
        .flatten()
        .find_map(|signed| signed.payload.moved_to.clone());
    state
}

/// Enregistrement silencieux : un échec n'empêche pas l'affichage.
pub fn save_state(state: &UpdateState) {
    let Some(path) = state_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = std::fs::write(path, json);
    }
}

/// Analyse et vérifie un `latest.json` : signature valide **et** clé de
/// version connue. Les messages sont des clés de traduction.
pub fn parse_and_verify(text: &str) -> Result<SignedLatest, String> {
    parse_and_verify_with(text, &trusted_release_keys())
}

/// [`parse_and_verify`] avec une liste de clés de version donnée.
fn parse_and_verify_with(text: &str, trusted: &[String]) -> Result<SignedLatest, String> {
    let signed: SignedLatest =
        serde_json::from_str(text).map_err(|_| "latest.json illisible".to_string())?;
    let verified = release::verify_latest(&signed, trusted).map_err(|e| e.to_string())?;
    if !verified.trusted {
        return Err("latest.json signé par une clé inconnue".to_string());
    }
    Ok(signed)
}

/// Télécharge et vérifie `latest.json` (bloquant, hors du fil GTK).
/// Adresses IPv4 d'abord, IPv6 ensuite, chaque famille dans l'ordre du
/// résolveur : la première tentative de connexion est celle qui a le plus
/// de chances d'aboutir sur un réseau d'atelier.
pub fn ipv4_first(mut addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    addrs.sort_by_key(|a| a.is_ipv6());
    addrs
}

fn resolve_ipv4_first(netloc: &str) -> std::io::Result<Vec<SocketAddr>> {
    let addrs = std::net::ToSocketAddrs::to_socket_addrs(netloc)?.collect();
    Ok(ipv4_first(addrs))
}

/// Client HTTP des vérifications et téléchargements : délai total donné,
/// délai de connexion par adresse, IPv4 d'abord.
pub fn agent(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(timeout)
        .timeout_connect(CONNECT_TIMEOUT)
        .resolver(resolve_ipv4_first)
        .build()
}

/// Erreur HTTP lisible, avec la cause de transport quand ureq n'en met
/// pas dans son message (un délai de connexion expiré ne donnait que
/// « Network Error »).
pub fn http_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        ureq::Error::Transport(t) => {
            let mut text = t.kind().to_string();
            if let Some(m) = t.message() {
                text.push_str(&format!(" ({m})"));
            }
            let mut source = std::error::Error::source(&t);
            while let Some(cause) = source {
                text.push_str(&format!(" : {cause}"));
                source = cause.source();
            }
            text
        }
    }
}

/// Pas de réseau (nom non résolu, connexion impossible) : une vérification
/// automatique ne laisse alors aucune trace (§N.9 : poste hors ligne).
fn is_offline(e: &ureq::Error) -> bool {
    matches!(
        e,
        ureq::Error::Transport(t)
            if matches!(t.kind(), ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed)
    )
}

/// Échec d'une vérification.
enum FetchError {
    /// Poste hors ligne.
    Offline(String),
    /// Toute autre erreur (HTTP, `latest.json` refusé…).
    Other(String),
}

impl FetchError {
    fn text(self) -> String {
        match self {
            Self::Offline(text) | Self::Other(text) => text,
        }
    }
}

pub fn fetch(url: &str) -> Result<SignedLatest, String> {
    fetch_detailed(url).map_err(FetchError::text)
}

fn fetch_detailed(url: &str) -> Result<SignedLatest, FetchError> {
    let response = agent(TIMEOUT)
        .get(url)
        .set("User-Agent", &format!("secmet/{INSTALLED_VERSION}"))
        .call()
        .map_err(|e| {
            if is_offline(&e) {
                FetchError::Offline(http_error(e))
            } else {
                FetchError::Other(http_error(e))
            }
        })?;
    let mut text = String::new();
    response
        .into_reader()
        .take(MAX_BODY)
        .read_to_string(&mut text)
        .map_err(|e| FetchError::Other(e.to_string()))?;
    parse_and_verify(&text).map_err(FetchError::Other)
}

/// Vérification complète : télécharge, vérifie, met à jour et enregistre
/// l'état. Toujours un état (jamais de panique ni de blocage long).
///
/// `automatic` : vérification de fond. Poste hors ligne : rien n'est
/// enregistré, ni date ni erreur (§N.9 ; jusqu'à la 0.6.7, « Vérification
/// impossible » et une nouvelle date s'affichaient, audit de logique du
/// 2026-12-08, L7). « Vérifier maintenant » montre toujours l'erreur.
pub fn check_now(automatic: bool) -> UpdateState {
    let mut state = load_state();
    match fetch_detailed(&url()) {
        Ok(signed) => {
            state.checked_at = Some(Utc::now());
            if signed.payload.moved_to.is_some() {
                state.moved = Some(signed.clone());
                state.moved_to = signed.payload.moved_to.clone();
            }
            state.latest = Some(signed);
            state.error = None;
        }
        Err(FetchError::Offline(_)) if automatic => return state,
        Err(e) => {
            state.checked_at = Some(Utc::now());
            state.error = Some(e.text());
        }
    }
    save_state(&state);
    state
}

/// Page de la version pour l'opérateur : dossier de `sha256sums_url`, et sur
/// GitHub `releases/download/<tag>` devient la page `releases/tag/<tag>`.
pub fn release_page_url(latest: &LatestRelease) -> String {
    let base = latest
        .sha256sums_url
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or(&latest.sha256sums_url);
    base.replacen("/releases/download/", "/releases/tag/", 1)
}

/// Notes de version dans `lang`, sinon français, anglais, puis n'importe
/// laquelle ; `None` si vides.
pub fn notes_for<'a>(latest: &'a LatestRelease, lang: &str) -> Option<&'a str> {
    [lang, "fr", "en"]
        .iter()
        .find_map(|l| latest.notes.get(*l))
        .or_else(|| latest.notes.values().next())
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use secmet_attest::sign::SigningIdentity;
    use std::collections::BTreeMap;

    fn latest(version: &str) -> LatestRelease {
        LatestRelease {
            version: version.to_string(),
            published_at: "2026-11-15".into(),
            notes: BTreeMap::from([("en".to_string(), "Fixes.".to_string())]),
            sha256sums_url:
                "https://github.com/hclcdev12/secmet/releases/download/v9.9.9/SHA256SUMS".into(),
            moved_to: None,
        }
    }

    /// `update-state.json` modifié : `latest` altéré ou signé par une clé
    /// inconnue oublié, déménagement du canal non signé ignoré (L13).
    #[test]
    fn the_saved_state_is_verified_again_on_load() {
        let key = SigningIdentity::from_seed(&[5u8; 32]);
        let trusted = vec![key.public_key_hex()];
        let mut moved = latest("9.9.9");
        moved.moved_to = Some("https://example.org/latest.json".into());
        let good = release::sign_latest(&key, &moved).unwrap();
        let state = UpdateState {
            latest: Some(good.clone()),
            moved_to: Some("https://attaquant.example/latest.json".into()),
            ..UpdateState::default()
        };
        let kept = verified_state(state, &trusted);
        assert_eq!(kept.latest, Some(good.clone()));
        assert_eq!(
            kept.moved_to.as_deref(),
            Some("https://example.org/latest.json")
        );

        let mut tampered = good.clone();
        tampered.payload.sha256sums_url = "https://attaquant.example/SHA256SUMS".into();
        let state = UpdateState {
            latest: Some(tampered),
            moved_to: Some("https://attaquant.example/latest.json".into()),
            ..UpdateState::default()
        };
        let dropped = verified_state(state, &trusted);
        assert_eq!(dropped.latest, None);
        assert_eq!(dropped.moved_to, None);

        // Nouveau canal, qui ne répète pas le déménagement : l'annonce
        // précédente est gardée (L7).
        let plain = release::sign_latest(&key, &latest("9.9.10")).unwrap();
        let state = UpdateState {
            latest: Some(plain.clone()),
            moved: Some(good.clone()),
            ..UpdateState::default()
        };
        let kept = verified_state(state, &trusted);
        assert_eq!(kept.latest, Some(plain.clone()));
        assert_eq!(
            kept.moved_to.as_deref(),
            Some("https://example.org/latest.json")
        );
        // Annonce altérée : oubliée.
        let mut forged = good.clone();
        forged.payload.moved_to = Some("https://attaquant.example/latest.json".into());
        let state = UpdateState {
            latest: Some(plain),
            moved: Some(forged),
            ..UpdateState::default()
        };
        let kept = verified_state(state, &trusted);
        assert_eq!((kept.moved, kept.moved_to), (None, None));

        let other = SigningIdentity::from_seed(&[8u8; 32]);
        let foreign = release::sign_latest(&other, &moved).unwrap();
        let state = UpdateState {
            latest: Some(foreign),
            ..UpdateState::default()
        };
        assert_eq!(verified_state(state, &trusted).latest, None);
    }

    #[test]
    fn unknown_release_key_is_refused_even_if_valid() {
        let other = SigningIdentity::from_seed(&[3u8; 32]);
        let signed = release::sign_latest(&other, &latest("9.9.9")).unwrap();
        let text = serde_json::to_string(&signed).unwrap();
        assert_eq!(
            parse_and_verify(&text).unwrap_err(),
            "latest.json signé par une clé inconnue"
        );
        assert_eq!(parse_and_verify("{").unwrap_err(), "latest.json illisible");
        let mut tampered = signed;
        tampered.payload.version = "9.9.8".into();
        assert!(parse_and_verify(&serde_json::to_string(&tampered).unwrap()).is_err());
    }

    #[test]
    fn any_listed_release_key_is_accepted() {
        let old = SigningIdentity::from_seed(&[5u8; 32]);
        let new = SigningIdentity::from_seed(&[6u8; 32]);
        let keys = vec![old.public_key_hex(), new.public_key_hex()];
        for id in [&old, &new] {
            let signed = release::sign_latest(id, &latest("9.9.9")).unwrap();
            let text = serde_json::to_string(&signed).unwrap();
            assert!(parse_and_verify_with(&text, &keys).is_ok());
            // Retirée de la liste : refusée.
            let others: Vec<String> = keys
                .iter()
                .filter(|k| **k != id.public_key_hex())
                .cloned()
                .collect();
            assert_eq!(
                parse_and_verify_with(&text, &others).unwrap_err(),
                "latest.json signé par une clé inconnue"
            );
        }
    }

    #[test]
    fn release_keys_are_well_formed() {
        let keys = trusted_release_keys();
        assert!(!keys.is_empty());
        for k in &keys {
            assert_eq!(k.len(), 64, "{k}");
            assert!(k
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        }
        let mut unique = keys.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), keys.len(), "clé de version en double");
    }

    #[test]
    fn live_key_scripts_trust_the_same_keys() {
        // secmet-app-update (magasin app/) et secmet-image-check (système de
        // la clé), au démarrage de la clé USB, ont leur propre liste
        // TRUST_KEYS : elles doivent rester celle-ci.
        for (name, script) in [
            (
                "secmet-app-update",
                include_str!("../packaging/live/overlay/usr/local/bin/secmet-app-update"),
            ),
            (
                "secmet-image-check",
                include_str!("../packaging/live/overlay/usr/local/bin/secmet-image-check"),
            ),
        ] {
            let block = script
                .split("TRUST_KEYS=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap();
            let mut script_keys: Vec<String> = block
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect();
            let mut keys = trusted_release_keys();
            script_keys.sort();
            keys.sort();
            assert_eq!(script_keys, keys, "{name}");
        }
    }

    #[test]
    fn availability_follows_installed_version() {
        let id = SigningIdentity::from_seed(&[4u8; 32]);
        let newer = UpdateState {
            latest: Some(release::sign_latest(&id, &latest("9.9.9")).unwrap()),
            ..Default::default()
        };
        assert_eq!(newer.available().map(|l| l.version.as_str()), Some("9.9.9"));
        let same = UpdateState {
            latest: Some(release::sign_latest(&id, &latest(INSTALLED_VERSION)).unwrap()),
            ..Default::default()
        };
        assert!(same.available().is_none());
        assert!(UpdateState::default().available().is_none());
    }

    #[test]
    fn due_after_interval_or_clock_rollback() {
        let now = Utc::now();
        assert!(UpdateState::default().is_due(now));
        let recent = UpdateState {
            checked_at: Some(now - chrono::Duration::hours(1)),
            ..Default::default()
        };
        assert!(!recent.is_due(now));
        let old = UpdateState {
            checked_at: Some(now - chrono::Duration::hours(25)),
            ..Default::default()
        };
        assert!(old.is_due(now));
        let future = UpdateState {
            checked_at: Some(now + chrono::Duration::hours(1)),
            ..Default::default()
        };
        assert!(future.is_due(now));
    }

    #[test]
    fn release_page_and_notes() {
        let l = latest("9.9.9");
        assert_eq!(
            release_page_url(&l),
            "https://github.com/hclcdev12/secmet/releases/tag/v9.9.9"
        );
        assert_eq!(notes_for(&l, "de"), Some("Fixes."));
        let mut empty = l.clone();
        empty.notes.clear();
        assert_eq!(notes_for(&empty, "fr"), None);
    }

    #[test]
    fn ipv4_addresses_come_first() {
        let v6a: SocketAddr = "[2a04:4e42::1]:443".parse().unwrap();
        let v6b: SocketAddr = "[2a04:4e42::2]:443".parse().unwrap();
        let v4a: SocketAddr = "185.199.108.1:443".parse().unwrap();
        let v4b: SocketAddr = "185.199.108.2:443".parse().unwrap();
        assert_eq!(
            ipv4_first(vec![v6a, v4a, v6b, v4b]),
            vec![v4a, v4b, v6a, v6b]
        );
    }

    /// Réseau réel : `cargo test -p secmet -- --ignored network`. Tant
    /// qu'aucune release n'est publiée, le canal répond 404 ; ensuite, le
    /// fichier doit être signé par la clé intégrée.
    #[test]
    #[ignore]
    fn network_channel_answers() {
        match fetch(DEFAULT_URL) {
            Ok(signed) => assert!(release::parse_version(&signed.payload.version).is_some()),
            Err(e) => assert_eq!(e, "HTTP 404", "canal injoignable ou réponse inattendue"),
        }
    }

    #[test]
    fn state_round_trip() {
        let state = UpdateState {
            checked_at: Some(Utc::now()),
            error: Some("HTTP 404".into()),
            ..Default::default()
        };
        let json = serde_json::to_string(&state).unwrap();
        let back: UpdateState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);
        let old: UpdateState = serde_json::from_str("{}").unwrap();
        assert_eq!(old, UpdateState::default());
    }
}
