//! Langue de rédaction du PDF (français, anglais, allemand).
//!
//! Seuls les libellés fixes de la mise en page sont traduits ici ; les
//! textes libres de l'attestation (méthode, réserves) sont rédigés par
//! l'appelant dans la langue voulue avant signature. Les gabarits utilisent
//! des marqueurs `{nom}` remplis par [`fill`].

/// Langue du certificat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// Français (langue historique des certificats).
    #[default]
    Fr,
    /// Anglais.
    En,
    /// Allemand.
    De,
}

impl Lang {
    /// Toutes les langues.
    pub const ALL: [Lang; 3] = [Lang::Fr, Lang::En, Lang::De];

    /// Libellés de cette langue.
    pub(crate) fn texts(self) -> &'static Texts {
        match self {
            Lang::Fr => &FR,
            Lang::En => &EN,
            Lang::De => &DE,
        }
    }
}

/// Remplace les marqueurs `{nom}` de `template`.
pub(crate) fn fill(template: &str, args: &[(&str, &str)]) -> String {
    let mut text = template.to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// Libellés fixes du PDF.
pub(crate) struct Texts {
    // ── Page de certificat ──
    pub title: &'static str,
    pub subtitle: &'static str,
    pub outcome_success: &'static str,
    pub outcome_failed: &'static str,
    pub outcome_cancelled: &'static str,
    /// `{level}`.
    pub banner_success: &'static str,
    pub banner_failed: &'static str,
    pub banner_cancelled: &'static str,
    pub operation_date: &'static str,
    pub card_machine: &'static str,
    /// Lot de plusieurs machines : nombre de machines, à la place de l'identité.
    pub machines_processed: &'static str,
    /// Préfixe de la série machine sous chaque ligne du tableau de lot.
    pub lot_machine_prefix: &'static str,
    pub card_medium: &'static str,
    pub card_details: &'static str,
    pub card_validation: &'static str,
    pub manufacturer: &'static str,
    pub model: &'static str,
    pub serial: &'static str,
    pub kind: &'static str,
    pub firmware: &'static str,
    pub capacity: &'static str,
    pub node: &'static str,
    /// `{capacity}`, `{bytes}`.
    pub capacity_bytes: &'static str,
    /// `{label}`, `{code}`.
    pub method: &'static str,
    pub not_classified: &'static str,
    pub result_success: &'static str,
    pub result_failed: &'static str,
    pub result_cancelled: &'static str,
    // ── Sort du support ──
    pub disposition: &'static str,
    pub disposition_reusable: &'static str,
    pub disposition_destroy_recommended: &'static str,
    pub disposition_destroy_required: &'static str,
    pub disposition_retry: &'static str,
    /// Étiquette dans la colonne résultat du tableau de lot.
    pub lot_destroy_tag: &'static str,
    pub lot_destroy_title: &'static str,
    pub lot_destroy_subtitle: &'static str,
    /// `{n}`.
    pub lot_destroy_banner: &'static str,
    pub lot_destroy_detail: &'static str,
    /// `{n}` : complément du bandeau de synthèse.
    pub lot_destroy_count: &'static str,
    /// Sort, raisons (les autres colonnes reprennent celles du lot).
    pub lot_destroy_columns: [&'static str; 2],
    pub operator: &'static str,
    pub software: &'static str,
    pub policy: &'static str,
    pub duration: &'static str,
    pub nist_category: &'static str,
    pub result: &'static str,
    pub start: &'static str,
    pub end: &'static str,
    pub caveats: &'static str,
    /// `{n}`.
    pub more_items: &'static str,
    pub evidence: &'static str,
    pub evidence_canaries: &'static str,
    pub evidence_probes: &'static str,
    pub blocks_read: &'static str,
    pub residual: &'static str,
    pub none: &'static str,
    pub evidence_digest: &'static str,
    pub canary_seed: &'static str,
    pub independent_check: &'static str,
    pub technical_report: &'static str,
    pub signing_key: &'static str,
    /// `{alg}`, `{id}`.
    pub signing_key_value: &'static str,
    pub public_key: &'static str,
    pub signature: &'static str,
    pub verification: &'static str,
    pub verification_value: &'static str,
    // ── Pied de page ──
    /// `{year}`.
    pub footer_notice: &'static str,
    /// `{id}`.
    pub footer_report_id: &'static str,
    /// `{page}`, `{total}`.
    pub footer_page: &'static str,
    /// `{day}`, `{month}`, `{year}`, `{time}`.
    pub date: &'static str,
    // ── Synthèse de lot ──
    pub lot_title: &'static str,
    pub lot_subtitle: &'static str,
    /// Disque, type, modèle, série, capacité, méthode, durée, résultat.
    pub lot_columns: [&'static str; 8],
    pub lot_success: &'static str,
    pub lot_failed: &'static str,
    pub lot_cancelled: &'static str,
    /// `{n}`, `{success}`.
    pub lot_all_ok: &'static str,
    pub lot_all_ok_detail: &'static str,
    /// `{n}`, `{failed}`.
    pub lot_all_failed: &'static str,
    pub lot_all_failed_detail: &'static str,
    /// `{n}`, `{success}`, `{failed}`.
    pub lot_mixed: &'static str,
    pub lot_mixed_detail: &'static str,
    pub generated_on: &'static str,
    pub card_session: &'static str,
    pub session_period: &'static str,
    pub lot_id: &'static str,
    pub attestations: &'static str,
    /// `{n}`, `{lot}`.
    pub attestations_value: &'static str,
    pub card_attestations: &'static str,
    // ── Métadonnées ──
    /// `{lot}`.
    pub doc_title_lot: &'static str,
    /// `{id}`.
    pub doc_title_single: &'static str,
    /// `{id}`.
    pub doc_title_session: &'static str,
}

impl Texts {
    /// Libellés de la colonne gauche des cartes (largeur bornée).
    #[cfg(test)]
    pub(crate) fn row_labels(&self) -> Vec<&'static str> {
        vec![
            self.operation_date,
            self.machines_processed,
            self.manufacturer,
            self.model,
            self.serial,
            self.kind,
            self.firmware,
            self.capacity,
            self.node,
            self.operator,
            self.software,
            self.policy,
            self.duration,
            self.nist_category,
            self.result,
            self.disposition,
            self.start,
            self.end,
            self.caveats,
            self.evidence,
            self.blocks_read,
            self.residual,
            self.evidence_digest,
            self.canary_seed,
            self.independent_check,
            self.technical_report,
            self.signing_key,
            self.public_key,
            self.signature,
            self.verification,
            self.session_period,
            self.lot_id,
            self.attestations,
        ]
    }
}

static FR: Texts = Texts {
    title: "CERTIFICAT D'EFFACEMENT",
    subtitle: "Rapport de destruction logique des données",
    outcome_success: "Effacement réussi",
    outcome_failed: "Effacement échoué",
    outcome_cancelled: "Effacement interrompu",
    banner_success: "Les données ont été irréversiblement effacées selon la méthode indiquée — catégorie NIST SP 800-88 : {level}.",
    banner_failed: "L'opération d'effacement n'a pas abouti : aucune catégorie NIST ne peut être revendiquée.",
    banner_cancelled: "L'opération a été interrompue par l'opérateur : aucune catégorie NIST ne peut être revendiquée.",
    operation_date: "Date de l'opération",
    card_machine: "Machine & équipement",
    machines_processed: "Machines traitées",
    lot_machine_prefix: "Machine S/N",
    card_medium: "Médium de stockage",
    card_details: "Détails de l'opération",
    card_validation: "Validation par relecture et attestation signée (Ed25519)",
    manufacturer: "Fabricant",
    model: "Modèle",
    serial: "Numéro de série",
    kind: "Type",
    firmware: "Firmware",
    capacity: "Capacité",
    node: "Nœud",
    capacity_bytes: "{capacity} ({bytes} octets)",
    method: "Méthode : {label} [{code}]",
    not_classified: "NON CLASSÉ",
    result_success: "SUCCÈS",
    result_failed: "ÉCHEC",
    result_cancelled: "INTERROMPU",
    disposition: "Sort du support",
    disposition_reusable: "Réemploi possible",
    disposition_destroy_recommended: "DESTRUCTION PHYSIQUE RECOMMANDÉE",
    disposition_destroy_required: "DESTRUCTION PHYSIQUE REQUISE",
    disposition_retry: "À relancer",
    lot_destroy_tag: "À DÉTRUIRE",
    lot_destroy_title: "BORDEREAU DE DESTRUCTION PHYSIQUE",
    lot_destroy_subtitle: "Supports à sortir du circuit de réemploi",
    lot_destroy_banner: "{n} support(s) à détruire physiquement",
    lot_destroy_detail: "Ces supports sont à remettre à une filière de destruction physique (ISO/IEC 21964) : l'effacement logiciel n'a pas abouti ou ne suffit pas à leur état.",
    lot_destroy_count: "{n} support(s) à détruire physiquement.",
    lot_destroy_columns: ["SORT", "RAISONS"],
    operator: "Opérateur",
    software: "Logiciel",
    policy: "Politique",
    duration: "Durée du processus",
    nist_category: "Catégorie NIST",
    result: "Résultat",
    start: "Début",
    end: "Fin",
    caveats: "Réserves",
    more_items: "… (+{n} autres, voir le JSON signé)",
    evidence: "Preuve",
    evidence_canaries: "Canaris ChaCha20 par bloc, relecture d'échantillons",
    evidence_probes: "Sondes SHA-256 avant / après",
    blocks_read: "Blocs relus / anomalies",
    residual: "Signatures résiduelles",
    none: "aucune",
    evidence_digest: "Empreinte des preuves",
    canary_seed: "Seed des canaris",
    independent_check: "Vérif. indépendante",
    technical_report: "Rapport technique",
    signing_key: "Clé de signature",
    signing_key_value: "{alg} · identifiant {id}",
    public_key: "Clé publique",
    signature: "Signature",
    verification: "Vérification",
    verification_value: "QR ou JSON joint, avec secmet-verify (clé publique seule).",
    footer_notice: "SecMet © {year} — Document généré automatiquement, toute altération invalide son caractère certificatif.",
    footer_report_id: "ID du Rapport : {id}",
    footer_page: "page {page}/{total}",
    date: "{day}/{month}/{year} à {time}",
    lot_title: "CERTIFICAT D'EFFACEMENT — LOT",
    lot_subtitle: "Rapport groupé de destruction logique des données",
    lot_columns: [
        "DISQUE", "TYPE", "MODÈLE", "SÉRIE", "CAPACITÉ", "MÉTHODE", "DURÉE", "RÉSULTAT",
    ],
    lot_success: "Succès",
    lot_failed: "Échec",
    lot_cancelled: "Interrompu",
    lot_all_ok: "Lot de {n} disque(s) — {success} succès",
    lot_all_ok_detail: "Tous les disques du lot ont été effacés avec succès.",
    lot_all_failed: "Lot de {n} disque(s) — {failed} échec(s)",
    lot_all_failed_detail: "Aucun disque du lot n'a abouti à un effacement réussi.",
    lot_mixed: "Lot de {n} disque(s) — {success} succès, {failed} échec(s)",
    lot_mixed_detail: "Le lot comporte des résultats mixtes ; consulter le tableau pour le détail.",
    generated_on: "Généré le",
    card_session: "Session",
    session_period: "Période session",
    lot_id: "ID du lot",
    attestations: "Attestations",
    attestations_value: "{n} attestation(s) Ed25519, une par disque (page et QR code dédiés), regroupées dans {lot}.json",
    card_attestations: "Attestations signées (Ed25519)",
    doc_title_lot: "Certificat d'effacement SecMet — lot {lot}",
    doc_title_single: "Certificat d'effacement SecMet — {id}",
    doc_title_session: "Certificats d'effacement SecMet — session {id}",
};

static EN: Texts = Texts {
    title: "ERASURE CERTIFICATE",
    subtitle: "Logical data destruction report",
    outcome_success: "Erasure successful",
    outcome_failed: "Erasure failed",
    outcome_cancelled: "Erasure interrupted",
    banner_success: "The data has been irreversibly erased using the stated method — NIST SP 800-88 category: {level}.",
    banner_failed: "The erasure operation did not complete: no NIST category can be claimed.",
    banner_cancelled: "The operation was interrupted by the operator: no NIST category can be claimed.",
    operation_date: "Operation date",
    card_machine: "Machine & equipment",
    machines_processed: "Machines processed",
    lot_machine_prefix: "Machine S/N",
    card_medium: "Storage medium",
    card_details: "Operation details",
    card_validation: "Read-back validation and signed attestation (Ed25519)",
    manufacturer: "Manufacturer",
    model: "Model",
    serial: "Serial number",
    kind: "Type",
    firmware: "Firmware",
    capacity: "Capacity",
    node: "Device",
    capacity_bytes: "{capacity} ({bytes} bytes)",
    method: "Method: {label} [{code}]",
    not_classified: "NOT CLASSIFIED",
    result_success: "SUCCESS",
    result_failed: "FAILED",
    result_cancelled: "INTERRUPTED",
    disposition: "Media disposition",
    disposition_reusable: "Fit for reuse",
    disposition_destroy_recommended: "PHYSICAL DESTRUCTION RECOMMENDED",
    disposition_destroy_required: "PHYSICAL DESTRUCTION REQUIRED",
    disposition_retry: "Retry",
    lot_destroy_tag: "DESTROY",
    lot_destroy_title: "PHYSICAL DESTRUCTION SLIP",
    lot_destroy_subtitle: "Media to be withdrawn from reuse",
    lot_destroy_banner: "{n} medium/media to destroy physically",
    lot_destroy_detail: "Hand these media over to a physical destruction channel (ISO/IEC 21964): software erasure did not complete or is not sufficient given their condition.",
    lot_destroy_count: "{n} medium/media to destroy physically.",
    lot_destroy_columns: ["DISPOSITION", "REASONS"],
    operator: "Operator",
    software: "Software",
    policy: "Policy",
    duration: "Process duration",
    nist_category: "NIST category",
    result: "Result",
    start: "Start",
    end: "End",
    caveats: "Caveats",
    more_items: "… (+{n} more, see the signed JSON)",
    evidence: "Evidence",
    evidence_canaries: "Per-block ChaCha20 canaries, sample read-back",
    evidence_probes: "SHA-256 probes before / after",
    blocks_read: "Blocks / anomalies",
    residual: "Residual signatures",
    none: "none",
    evidence_digest: "Evidence digest",
    canary_seed: "Canary seed",
    independent_check: "Independent check",
    technical_report: "Technical report",
    signing_key: "Signing key",
    signing_key_value: "{alg} · key ID {id}",
    public_key: "Public key",
    signature: "Signature",
    verification: "Verification",
    verification_value: "QR code or attached JSON, with secmet-verify (public key only).",
    footer_notice: "SecMet © {year} — Automatically generated document; any alteration voids its certifying value.",
    footer_report_id: "Report ID: {id}",
    footer_page: "page {page}/{total}",
    date: "{year}-{month}-{day} at {time}",
    lot_title: "ERASURE CERTIFICATE — BATCH",
    lot_subtitle: "Grouped logical data destruction report",
    lot_columns: [
        "DISK", "TYPE", "MODEL", "SERIAL", "CAPACITY", "METHOD", "TIME", "RESULT",
    ],
    lot_success: "Success",
    lot_failed: "Failed",
    lot_cancelled: "Aborted",
    lot_all_ok: "Batch of {n} disk(s) — {success} succeeded",
    lot_all_ok_detail: "All disks in the batch were erased successfully.",
    lot_all_failed: "Batch of {n} disk(s) — {failed} failed",
    lot_all_failed_detail: "No disk in the batch was erased successfully.",
    lot_mixed: "Batch of {n} disk(s) — {success} succeeded, {failed} failed",
    lot_mixed_detail: "The batch has mixed results; see the table for details.",
    generated_on: "Generated on",
    card_session: "Session",
    session_period: "Session period",
    lot_id: "Batch ID",
    attestations: "Attestations",
    attestations_value: "{n} Ed25519 attestation(s), one per disk (dedicated page and QR code), bundled in {lot}.json",
    card_attestations: "Signed attestations (Ed25519)",
    doc_title_lot: "SecMet erasure certificate — batch {lot}",
    doc_title_single: "SecMet erasure certificate — {id}",
    doc_title_session: "SecMet erasure certificates — session {id}",
};

static DE: Texts = Texts {
    title: "LÖSCHZERTIFIKAT",
    subtitle: "Bericht über die logische Datenvernichtung",
    outcome_success: "Löschung erfolgreich",
    outcome_failed: "Löschung fehlgeschlagen",
    outcome_cancelled: "Löschung abgebrochen",
    banner_success: "Die Daten wurden mit der angegebenen Methode unwiderruflich gelöscht — NIST SP 800-88-Kategorie: {level}.",
    banner_failed: "Die Löschung wurde nicht abgeschlossen: Es kann keine NIST-Kategorie beansprucht werden.",
    banner_cancelled: "Der Vorgang wurde vom Bediener abgebrochen: Es kann keine NIST-Kategorie beansprucht werden.",
    operation_date: "Datum des Vorgangs",
    card_machine: "Rechner & Ausstattung",
    machines_processed: "Bearbeitete Rechner",
    lot_machine_prefix: "Rechner-S/N",
    card_medium: "Speichermedium",
    card_details: "Details des Vorgangs",
    card_validation: "Prüfung durch Rücklesen und signierte Bescheinigung (Ed25519)",
    manufacturer: "Hersteller",
    model: "Modell",
    serial: "Seriennummer",
    kind: "Typ",
    firmware: "Firmware",
    capacity: "Kapazität",
    node: "Gerät",
    capacity_bytes: "{capacity} ({bytes} Bytes)",
    method: "Methode: {label} [{code}]",
    not_classified: "NICHT KLASSIFIZIERT",
    result_success: "ERFOLGREICH",
    result_failed: "FEHLGESCHLAGEN",
    result_cancelled: "ABGEBROCHEN",
    disposition: "Verbleib",
    disposition_reusable: "Wiederverwendung möglich",
    disposition_destroy_recommended: "PHYSISCHE VERNICHTUNG EMPFOHLEN",
    disposition_destroy_required: "PHYSISCHE VERNICHTUNG ERFORDERLICH",
    disposition_retry: "Erneut versuchen",
    lot_destroy_tag: "VERNICHTEN",
    lot_destroy_title: "VERNICHTUNGSSCHEIN",
    lot_destroy_subtitle: "Aus der Wiederverwendung zu nehmende Datenträger",
    lot_destroy_banner: "{n} Datenträger physisch zu vernichten",
    lot_destroy_detail: "Diese Datenträger sind einer physischen Vernichtung (ISO/IEC 21964) zuzuführen: Die Software-Löschung wurde nicht abgeschlossen oder reicht bei ihrem Zustand nicht aus.",
    lot_destroy_count: "{n} Datenträger physisch zu vernichten.",
    lot_destroy_columns: ["VERBLEIB", "GRÜNDE"],
    operator: "Bediener",
    software: "Software",
    policy: "Richtlinie",
    duration: "Prozessdauer",
    nist_category: "NIST-Kategorie",
    result: "Ergebnis",
    start: "Beginn",
    end: "Ende",
    caveats: "Vorbehalte",
    more_items: "… (+{n} weitere, siehe signiertes JSON)",
    evidence: "Nachweis",
    evidence_canaries: "ChaCha20-Kanarien je Block, Rücklesen von Stichproben",
    evidence_probes: "SHA-256-Sonden vorher / nachher",
    blocks_read: "Blöcke / Anomalien",
    residual: "Restsignaturen",
    none: "keine",
    evidence_digest: "Nachweis-Hash",
    canary_seed: "Kanarien-Seed",
    independent_check: "Unabh. Prüfung",
    technical_report: "Techn. Bericht",
    signing_key: "Signaturschlüssel",
    signing_key_value: "{alg} · Kennung {id}",
    public_key: "Öffentl. Schlüssel",
    signature: "Signatur",
    verification: "Überprüfung",
    verification_value: "QR-Code oder beigefügtes JSON, mit secmet-verify (nur öffentlicher Schlüssel).",
    footer_notice: "SecMet © {year} — Automatisch erstelltes Dokument; jede Veränderung hebt seine Beweiskraft auf.",
    footer_report_id: "Berichts-ID: {id}",
    footer_page: "Seite {page}/{total}",
    date: "{day}.{month}.{year} um {time}",
    lot_title: "LÖSCHZERTIFIKAT — CHARGE",
    lot_subtitle: "Sammelbericht über die logische Datenvernichtung",
    lot_columns: [
        "GERÄT", "TYP", "MODELL", "SERIE", "KAPAZITÄT", "METHODE", "DAUER", "ERGEBNIS",
    ],
    lot_success: "Erfolg",
    lot_failed: "Fehler",
    lot_cancelled: "Abbruch",
    lot_all_ok: "Charge mit {n} Datenträger(n) — {success} erfolgreich",
    lot_all_ok_detail: "Alle Datenträger der Charge wurden erfolgreich gelöscht.",
    lot_all_failed: "Charge mit {n} Datenträger(n) — {failed} fehlgeschlagen",
    lot_all_failed_detail: "Bei keinem Datenträger der Charge war die Löschung erfolgreich.",
    lot_mixed: "Charge mit {n} Datenträger(n) — {success} erfolgreich, {failed} fehlgeschlagen",
    lot_mixed_detail: "Die Charge enthält gemischte Ergebnisse; Einzelheiten siehe Tabelle.",
    generated_on: "Erstellt am",
    card_session: "Sitzung",
    session_period: "Sitzungszeitraum",
    lot_id: "Chargen-ID",
    attestations: "Bescheinigungen",
    attestations_value: "{n} Ed25519-Bescheinigung(en), eine pro Datenträger (eigene Seite und QR-Code), zusammengefasst in {lot}.json",
    card_attestations: "Signierte Bescheinigungen (Ed25519)",
    doc_title_lot: "SecMet-Löschzertifikat — Charge {lot}",
    doc_title_single: "SecMet-Löschzertifikat — {id}",
    doc_title_session: "SecMet-Löschzertifikate — Sitzung {id}",
};

/// Libellé d'une raison du sort du support (code stable de
/// `secmet_core::disposition::DispositionReason`) ; le code lui-même si
/// inconnu.
pub fn reason_label(code: &str, lang: Lang) -> String {
    let (fr, en, de) = match code {
        "SmartFailing" => (
            "SMART : panne prédite",
            "SMART: failure predicted",
            "SMART: Ausfall vorhergesagt",
        ),
        "ReallocatedAboveThreshold" => (
            "secteurs réalloués au-delà du seuil",
            "reallocated sectors above threshold",
            "neu zugewiesene Sektoren über dem Schwellenwert",
        ),
        "PendingOrUncorrectable" => (
            "secteurs en attente ou non corrigibles",
            "pending or uncorrectable sectors",
            "ausstehende oder nicht korrigierbare Sektoren",
        ),
        "ReliabilityDegraded" => (
            "NVMe : fiabilité dégradée",
            "NVMe: reliability degraded",
            "NVMe: Zuverlässigkeit beeinträchtigt",
        ),
        "MediaErrors" => (
            "NVMe : erreurs d'intégrité média",
            "NVMe: media integrity errors",
            "NVMe: Medienintegritätsfehler",
        ),
        "SpareBelowThreshold" => (
            "NVMe : réserve sous le seuil",
            "NVMe: spare below threshold",
            "NVMe: Reserve unter dem Schwellenwert",
        ),
        "EnduranceExhausted" => (
            "NVMe : endurance épuisée",
            "NVMe: endurance exhausted",
            "NVMe: Lebensdauer erschöpft",
        ),
        "UnreadableSectors" => (
            "secteurs illisibles à la relecture : des données peuvent y subsister",
            "unreadable sectors on read-back: data may remain there",
            "beim Rücklesen unlesbare Sektoren: Daten können dort verbleiben",
        ),
        "WritesNotPersisted" => (
            "écritures acquittées mais non persistantes",
            "writes acknowledged but not persisted",
            "Schreibvorgänge bestätigt, aber nicht gespeichert",
        ),
        "FirmwareIneffective" => (
            "commande firmware acquittée sans effet",
            "firmware command acknowledged without effect",
            "Firmware-Befehl ohne Wirkung bestätigt",
        ),
        "ReadOnlyMedia" => (
            "média en lecture seule",
            "read-only media",
            "schreibgeschütztes Medium",
        ),
        "LockedWithoutPassword" => (
            "verrou ATA Security sans mot de passe connu",
            "ATA Security lock without a known password",
            "ATA-Security-Sperre ohne bekanntes Passwort",
        ),
        "ReallocatedNotOverwritten" => (
            "secteurs réalloués hors de portée de l'écriture hôte",
            "reallocated sectors out of reach of the host overwrite",
            "neu zugewiesene Sektoren außerhalb der Host-Überschreibung",
        ),
        "Cancelled" => (
            "arrêt par l'opérateur",
            "cancelled by the operator",
            "vom Bediener abgebrochen",
        ),
        "IoError" => (
            "erreur d'entrée/sortie hors média",
            "input/output error outside the media",
            "Ein-/Ausgabefehler außerhalb des Mediums",
        ),
        "FirmwareFailure" => (
            "échec rendu par le firmware",
            "failure reported by the firmware",
            "von der Firmware gemeldeter Fehler",
        ),
        "NoMethod" => (
            "aucune méthode exécutable",
            "no executable method",
            "keine ausführbare Methode",
        ),
        "Blocked" => (
            "blocage levable par l'opérateur",
            "blocker the operator can lift",
            "vom Bediener behebbare Blockierung",
        ),
        "HiddenAreaNotErased" => (
            "zone cachée du disque (HPA/DCO/AMA) non effacée : des données peuvent y subsister",
            "hidden disk area (HPA/DCO/AMA) not erased: data may remain there",
            "verborgener Datenträgerbereich (HPA/DCO/AMA) nicht gelöscht: Daten können dort verbleiben",
        ),
        "Protected" => (
            "cible protégée (système, montée, swap, volume)",
            "protected target (system, mounted, swap, volume)",
            "geschütztes Ziel (System, eingehängt, Swap, Volume)",
        ),
        other => return other.to_string(),
    };
    match lang {
        Lang::Fr => fr,
        Lang::En => en,
        Lang::De => de,
    }
    .to_string()
}

/// Libellé d'un sort du support.
pub fn disposition_label(disposition: crate::model::Disposition, lang: Lang) -> &'static str {
    use crate::model::Disposition;
    let t = lang.texts();
    match disposition {
        Disposition::Reusable => t.disposition_reusable,
        Disposition::DestroyRecommended => t.disposition_destroy_recommended,
        Disposition::DestroyRequired => t.disposition_destroy_required,
        Disposition::Retry => t.disposition_retry,
    }
}
