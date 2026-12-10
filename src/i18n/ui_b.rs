//! Table de traduction `(fr, en, de)` — partie `ui_b` : effacement,
//! vérification, certificat PDF, TestDisk.

pub(super) const TABLE: &[(&str, &str, &str)] = &[
    // ── Glossaire partagé ──
    ("Annuler", "Cancel", "Abbrechen"),
    ("Fermer", "Close", "Schließen"),
    ("Valider", "Apply", "Übernehmen"),
    ("Générer le PDF", "Generate PDF", "PDF erzeugen"),
    ("Autorisation requise", "Authorization required", "Berechtigung erforderlich"),
    (
        "Session administrateur absente",
        "Administrator session missing",
        "Administratorsitzung fehlt",
    ),
    ("EN ATTENTE", "PENDING", "WARTEND"),
    ("EN COURS", "RUNNING", "LÄUFT"),
    ("TERMINÉ", "DONE", "FERTIG"),
    ("ARRÊT…", "STOPPING…", "STOPPT…"),
    ("ARRÊTÉ", "STOPPED", "GESTOPPT"),
    ("ARRÊT ANNULÉ", "STOP CANCELLED", "STOPP ABGEBROCHEN"),
    ("ÉCHEC", "FAILED", "FEHLER"),
    ("À DÉTRUIRE", "DESTROY", "VERNICHTEN"),
    // ── erase.rs ──
    (
        "{base} — {passes} passe pseudo-aléatoire + zéros",
        "{base} — {passes} pseudo-random pass + zeros",
        "{base} — {passes} Pseudozufallsdurchgang + Nullen",
    ),
    (
        "{base} — {passes} passes pseudo-aléatoires + zéros",
        "{base} — {passes} pseudo-random passes + zeros",
        "{base} — {passes} Pseudozufallsdurchgänge + Nullen",
    ),
    ("Bloqué", "Blocked", "Blockiert"),
    ("Refusé", "Refused", "Abgelehnt"),
    (" — consigne : {guidance}", " — guidance: {guidance}", " — Hinweis: {guidance}"),
    (" · reste ~{eta}", " · ~{eta} left", " · noch ~{eta}"),
    (
        " · en cours (durée inconnue)",
        " · in progress (duration unknown)",
        " · läuft (Dauer unbekannt)",
    ),
    ("Démarrage…", "Starting…", "Wird gestartet…"),
    (
        "Arrêt demandé — interruption à la prochaine frontière",
        "Stop requested — interrupting at the next boundary",
        "Stopp angefordert — Unterbrechung an der nächsten Grenze",
    ),
    (
        "Arrêt demandé — la commande firmware en cours ne peut pas être interrompue : arrêt dès qu'elle rend la main",
        "Stop requested — the running firmware command cannot be interrupted: stopping as soon as it returns",
        "Stopp angefordert — der laufende Firmware-Befehl kann nicht unterbrochen werden: Stopp, sobald er zurückkehrt",
    ),
    ("Arrêter l'effacement", "Stop the erasure", "Löschung anhalten"),
    ("{method} · préparation", "{method} · preparing", "{method} · Vorbereitung"),
    (" · arrêt demandé", " · stop requested", " · Stopp angefordert"),
    (
        "Commande firmware en cours : non interruptible",
        "Firmware command in progress: cannot be interrupted",
        "Firmware-Befehl läuft: nicht unterbrechbar",
    ),
    (
        "Étape {n} : {method} (NIST {level})",
        "Step {n}: {method} (NIST {level})",
        "Schritt {n}: {method} (NIST {level})",
    ),
    ("OK — {method} (NIST {level})", "OK — {method} (NIST {level})", "OK — {method} (NIST {level})"),
    (
        "OK — {method} (NIST {level}) · destruction physique recommandée",
        "OK — {method} (NIST {level}) · physical destruction recommended",
        "OK — {method} (NIST {level}) · physische Vernichtung empfohlen",
    ),
    (
        "Destruction physique requise : {reasons}.",
        "Physical destruction required: {reasons}.",
        "Physische Vernichtung erforderlich: {reasons}.",
    ),
    ("À relancer : {reasons}.", "Retry: {reasons}.", "Erneut versuchen: {reasons}."),
    (" Consigne : {guidance}.", " Guidance: {guidance}.", " Hinweis: {guidance}."),
    ("Marquer à détruire", "Mark for destruction", "Zur Vernichtung markieren"),
    (
        "Sortir ce disque du circuit de réemploi sans effacement : le certificat et le lot \
         porteront « destruction physique requise ».",
        "Withdraw this disk from reuse without erasing it: the certificate and the batch will \
         state \"physical destruction required\".",
        "Diesen Datenträger ohne Löschung aus der Wiederverwendung nehmen: Zertifikat und Charge \
         tragen dann „physische Vernichtung erforderlich“.",
    ),
    (
        "Ce disque est en lecture seule : aucune écriture n'est possible et aucun effacement \
         logiciel ne peut aboutir. Vous pouvez le sortir du circuit de réemploi : le certificat et \
         le lot porteront « destruction physique requise ».",
        "This disk is read-only: nothing can be written to it and no software erasure can \
         succeed. You can withdraw it from reuse: the certificate and the batch will state \
         \"physical destruction required\".",
        "Dieser Datenträger ist schreibgeschützt: Es kann nichts geschrieben werden und keine \
         Software-Löschung kann gelingen. Sie können ihn aus der Wiederverwendung nehmen: \
         Zertifikat und Charge tragen dann „physische Vernichtung erforderlich“.",
    ),
    (
        "Sortir {disk} du circuit de réemploi ?",
        "Withdraw {disk} from reuse?",
        "{disk} aus der Wiederverwendung nehmen?",
    ),
    (
        "Terminez ou attendez la fin des effacements avant de marquer un disque à détruire.",
        "Finish or wait for the erasures to end before marking a disk for destruction.",
        "Beenden Sie die Löschungen oder warten Sie deren Ende ab, bevor Sie einen Datenträger \
         zur Vernichtung markieren.",
    ),
    (
        "Ce disque est verrouillé par un mot de passe ATA que SecMet ne contourne jamais. Si vous \
         connaissez le mot de passe du propriétaire, fermez ce dialogue, utilisez le bouton \
         « Déverrouiller » puis relancez l'effacement. Sans ce mot de passe, vous pouvez le sortir \
         du circuit de réemploi : le certificat et le lot porteront « destruction physique \
         requise ».",
        "This disk is locked by an ATA password that SecMet never bypasses. If you know the \
         owner's password, close this dialog, use the \"Unlock\" button, then run the erasure \
         again. Without that password, you can withdraw it from reuse: the certificate and the \
         batch will state \"physical destruction required\".",
        "Dieser Datenträger ist durch ein ATA-Passwort gesperrt, das SecMet niemals umgeht. Wenn \
         Sie das Passwort des Eigentümers kennen, schließen Sie diesen Dialog, verwenden Sie die \
         Schaltfläche „Entsperren“ und starten Sie die Löschung erneut. Ohne dieses Passwort \
         können Sie ihn aus der Wiederverwendung nehmen: Zertifikat und Charge tragen dann \
         „physische Vernichtung erforderlich“.",
    ),
    (
        " — destruction physique recommandée après effacement (état du disque)",
        " — physical destruction recommended after erasure (disk condition)",
        " — physische Vernichtung nach der Löschung empfohlen (Zustand des Datenträgers)",
    ),
    (
        "déverrouiller le disque avec son mot de passe ATA",
        "unlock the disk with its ATA password",
        "den Datenträger mit seinem ATA-Passwort entsperren",
    ),
    (
        "couper puis remettre l'alimentation du disque",
        "power-cycle the disk",
        "die Stromversorgung des Datenträgers aus- und wieder einschalten",
    ),
    (
        "attendre la fin du sanitize en cours",
        "wait for the running sanitize to finish",
        "das Ende des laufenden Sanitize abwarten",
    ),
    (
        "Sortie du mode Failure ({method})",
        "Leaving Failure mode ({method})",
        "Failure-Modus wird beendet ({method})",
    ),
    (
        "disque en mode Failure sans sanitize disponible pour l'en sortir",
        "disk in Failure mode with no sanitize available to clear it",
        "Datenträger im Failure-Modus, kein Sanitize verfügbar, um ihn zu beenden",
    ),
    (
        "dégeler par mise en veille",
        "unfreeze by suspend-to-RAM",
        "per Standby auftauen",
    ),
    (
        "retirer le mot de passe ATA posé par un tiers",
        "remove the ATA password set by a third party",
        "das von Dritten gesetzte ATA-Passwort entfernen",
    ),
    (
        "brancher le disque en SATA natif plutôt que sur un pont USB",
        "attach the disk natively over SATA rather than a USB bridge",
        "den Datenträger nativ per SATA statt über eine USB-Bridge anschließen",
    ),
    (
        "retirer la zone cachée (HPA) avec le bouton « Retirer la zone cachée » du disque, ou démarrer le poste sur la clé SecMet, puis relancer",
        "remove the hidden area (HPA) with the disk's « Remove hidden area » button, or boot the computer from the SecMet key, then run again",
        "den verborgenen Bereich (HPA) mit der Schaltfläche « Verborgenen Bereich entfernen » des Datenträgers entfernen oder den Rechner vom SecMet-Stick starten, dann erneut starten",
    ),
    ("Retirer la zone cachée", "Remove hidden area", "Verborgenen Bereich entfernen"),
    (
        "Faire retirer par le système la zone cachée (HPA) de ce disque jusqu'à son prochain arrêt, pour effacer et certifier toute sa capacité.",
        "Have the system remove this disk's hidden area (HPA) until it is next powered off, so that its whole capacity can be erased and certified.",
        "Den verborgenen Bereich (HPA) dieses Datenträgers bis zum nächsten Ausschalten vom System entfernen lassen, damit die gesamte Kapazität gelöscht und zertifiziert werden kann.",
    ),
    (
        "Terminez ou attendez la fin des effacements avant de retirer une zone cachée.",
        "Finish or wait for the erasures to end before removing a hidden area.",
        "Beenden Sie die Löschvorgänge oder warten Sie deren Ende ab, bevor Sie einen verborgenen Bereich entfernen.",
    ),
    (
        "Retirer la zone cachée de {disk} ?",
        "Remove the hidden area of {disk}?",
        "Verborgenen Bereich von {disk} entfernen?",
    ),
    (
        "Le constructeur a masqué la fin de ce disque (zone cachée HPA, souvent une partition de récupération) : sans la retirer, SecMet ne peut ni l'effacer ni certifier le disque.\n\nLe système la retire jusqu'au prochain arrêt du disque : rien n'est écrit sur le disque, il est déconnecté puis reconnecté quelques secondes, puis la liste est rafraîchie. Le disque pourra alors être effacé en entier, zone cachée comprise.\n\nContinuer ?",
        "The manufacturer hid the end of this disk (HPA hidden area, often a recovery partition): unless it is removed, SecMet can neither erase it nor certify the disk.\n\nThe system removes it until the disk is next powered off: nothing is written to the disk, it is disconnected and reconnected for a few seconds, then the list is refreshed. The disk can then be erased in full, hidden area included.\n\nContinue?",
        "Der Hersteller hat das Ende dieses Datenträgers verborgen (HPA, oft eine Wiederherstellungspartition): Ohne ihn zu entfernen, kann SecMet ihn weder löschen noch den Datenträger zertifizieren.\n\nDas System entfernt ihn bis zum nächsten Ausschalten des Datenträgers: Es wird nichts auf den Datenträger geschrieben, er wird für einige Sekunden getrennt und wieder verbunden, dann wird die Liste aktualisiert. Danach kann der Datenträger vollständig gelöscht werden, einschließlich des verborgenen Bereichs.\n\nFortfahren?",
    ),
    (
        "Retrait de la zone cachée de {disk}…",
        "Removing the hidden area of {disk}…",
        "Verborgener Bereich von {disk} wird entfernt…",
    ),
    ("Zone cachée toujours présente", "Hidden area still present", "Verborgener Bereich noch vorhanden"),
    (
        "La zone cachée de {disk} n'a pas pu être retirée : le BIOS du poste la verrouille. Branchez le disque sur un autre poste (ou démarrez celui-ci sur la clé SecMet) ; sinon le disque ne peut pas être certifié.",
        "The hidden area of {disk} could not be removed: the computer's BIOS locks it. Connect the disk to another computer (or boot this one from the SecMet key); otherwise the disk cannot be certified.",
        "Der verborgene Bereich von {disk} konnte nicht entfernt werden: Das BIOS des Rechners sperrt ihn. Schließen Sie den Datenträger an einen anderen Rechner an (oder starten Sie diesen vom SecMet-Stick); andernfalls kann der Datenträger nicht zertifiziert werden.",
    ),
    ("Zone cachée retirée", "Hidden area removed", "Verborgener Bereich entfernt"),
    (
        "Zone cachée retirée jusqu'au prochain arrêt du disque : {disk} est vu en entier ({after} secteurs au lieu de {before}). La liste est rafraîchie ; lancez l'effacement sans éteindre ni débrancher le disque.",
        "Hidden area removed until the disk is next powered off: {disk} is now seen in full ({after} sectors instead of {before}). The list is refreshed; start the erasure without powering off or unplugging the disk.",
        "Verborgener Bereich bis zum nächsten Ausschalten des Datenträgers entfernt: {disk} wird vollständig erkannt ({after} Sektoren statt {before}). Die Liste wird aktualisiert; starten Sie das Löschen, ohne den Datenträger auszuschalten oder zu trennen.",
    ),
    ("Zone cachée", "Hidden area", "Verborgener Bereich"),
    (
        "Le disque {disk} a changé depuis l'affichage de la liste (numéro de série affiché : {shown}, trouvé : {found}). Rien n'a été effacé. Rafraîchissez la liste, vérifiez le disque puis relancez.",
        "Disk {disk} has changed since the list was shown (serial number shown: {shown}, found: {found}). Nothing was erased. Refresh the list, check the disk, then start again.",
        "Der Datenträger {disk} hat sich seit der Anzeige der Liste geändert (angezeigte Seriennummer: {shown}, gefunden: {found}). Es wurde nichts gelöscht. Aktualisieren Sie die Liste, prüfen Sie den Datenträger und starten Sie erneut.",
    ),
    (
        "Le disque {disk} a changé depuis l'affichage de la liste (taille affichée : {shown}, trouvée : {found}). Rien n'a été effacé. Rafraîchissez la liste, vérifiez le disque puis relancez.",
        "Disk {disk} has changed since the list was shown (size shown: {shown}, found: {found}). Nothing was erased. Refresh the list, check the disk, then start again.",
        "Der Datenträger {disk} hat sich seit der Anzeige der Liste geändert (angezeigte Größe: {shown}, gefunden: {found}). Es wurde nichts gelöscht. Aktualisieren Sie die Liste, prüfen Sie den Datenträger und starten Sie erneut.",
    ),
    (
        "Le disque {disk} a changé depuis l'affichage de la liste (modèle, numéro de série ou firmware différent). Rien n'a été effacé. Rafraîchissez la liste, vérifiez le disque puis relancez.",
        "Disk {disk} has changed since the list was shown (different model, serial number or firmware). Nothing was erased. Refresh the list, check the disk, then start again.",
        "Der Datenträger {disk} hat sich seit der Anzeige der Liste geändert (anderes Modell, andere Seriennummer oder Firmware). Es wurde nichts gelöscht. Aktualisieren Sie die Liste, prüfen Sie den Datenträger und starten Sie erneut.",
    ),
    ("Interrompu", "Interrupted", "Unterbrochen"),
    ("Échec", "Failed", "Fehlgeschlagen"),
    ("Échec effacement {disk}", "Erasure failed: {disk}", "Löschung fehlgeschlagen: {disk}"),
    (
        "Partie visible effacée, mais zone cachée du disque hors d'atteinte : effacement non certifié.\n\n{detail}\n\n{verdict}",
        "Visible area erased, but a hidden area of the disk is out of reach: erasure not certified.\n\n{detail}\n\n{verdict}",
        "Sichtbarer Bereich gelöscht, aber ein verborgener Bereich des Datenträgers ist nicht erreichbar: Löschung nicht zertifiziert.\n\n{detail}\n\n{verdict}",
    ),
    (
        "Aucune étape du plan n'a abouti.\n\n{detail}\n\n{verdict}",
        "No step of the plan succeeded.\n\n{detail}\n\n{verdict}",
        "Kein Schritt des Plans war erfolgreich.\n\n{detail}\n\n{verdict}",
    ),
    ("Vérification : non effectuée", "Verification: not performed", "Prüfung: nicht durchgeführt"),
    ("Effacement impossible : {disk}", "Erasure impossible: {disk}", "Löschung nicht möglich: {disk}"),
    (
        "<b>✅ Toutes les opérations sont terminées ({done}/{total})</b>",
        "<b>✅ All operations are complete ({done}/{total})</b>",
        "<b>✅ Alle Vorgänge abgeschlossen ({done}/{total})</b>",
    ),
    (
        "🔄 En cours... ({done}/{total})",
        "🔄 In progress... ({done}/{total})",
        "🔄 Läuft... ({done}/{total})",
    ),
    // ── verify.rs ──
    (
        "Vérification : OK — {checked} blocs relus, {anomalies} anomalie, aucune signature résiduelle",
        "Verification: OK — {checked} blocks re-read, {anomalies} anomaly, no residual signature",
        "Prüfung: OK — {checked} Blöcke erneut gelesen, {anomalies} Anomalie, keine Restsignatur",
    ),
    (
        "Vérification : OK (validée par le composant système)",
        "Verification: OK (validated by the system component)",
        "Prüfung: OK (von der Systemkomponente bestätigt)",
    ),
    (
        "Vérification : non effectuée (interrompu)",
        "Verification: not performed (interrupted)",
        "Prüfung: nicht durchgeführt (unterbrochen)",
    ),
    (
        "Vérification : KO — {anomalies} anomalie{signatures}",
        "Verification: FAILED — {anomalies} anomaly{signatures}",
        "Prüfung: FEHLER — {anomalies} Anomalie{signatures}",
    ),
    (
        "Vérification : KO — {anomalies} anomalies{signatures}",
        "Verification: FAILED — {anomalies} anomalies{signatures}",
        "Prüfung: FEHLER — {anomalies} Anomalien{signatures}",
    ),
    (
        "Vérification : non effectuée (échec de l'effacement)",
        "Verification: not performed (erasure failed)",
        "Prüfung: nicht durchgeführt (Löschung fehlgeschlagen)",
    ),
    ("Aucun détail disponible", "No details available", "Keine Details verfügbar"),
    ("Détails de la vérification", "Verification details", "Details der Prüfung"),
    // ── pdf_ui.rs ──
    ("Certificat PDF", "PDF certificate", "PDF-Zertifikat"),
    (
        "Aucune session terminée n'est disponible pour générer un certificat.",
        "No completed session is available to generate a certificate.",
        "Keine abgeschlossene Sitzung zum Erzeugen eines Zertifikats verfügbar.",
    ),
    ("Générer le certificat PDF", "Generate the PDF certificate", "PDF-Zertifikat erzeugen"),
    ("Nom de l'opérateur", "Operator name", "Name des Bedieners"),
    ("Votre nom", "Your name", "Ihr Name"),
    ("Format du certificat", "Certificate format", "Zertifikatsformat"),
    ("Une page par disque", "One page per disk", "Eine Seite pro Datenträger"),
    ("Certificat groupé (lot)", "Grouped certificate (batch)", "Sammelzertifikat (Los)"),
    (
        "Cochez les disques à inclure. Individuel : une page par disque dans le PDF. Groupé : un certificat unique avec tableau de lot (plusieurs pages si nécessaire).",
        "Tick the disks to include. Individual: one page per disk in the PDF. Grouped: a single certificate with a batch table (several pages if needed).",
        "Wählen Sie die einzubeziehenden Datenträger. Einzeln: eine Seite pro Datenträger im PDF. Gesammelt: ein einziges Zertifikat mit Lostabelle (bei Bedarf mehrere Seiten).",
    ),
    (
        "Aucun disque terminé dans cette session.",
        "No disk completed in this session.",
        "Kein Datenträger in dieser Sitzung abgeschlossen.",
    ),
    (
        "Indiquez le nom de l'opérateur.",
        "Enter the operator name.",
        "Geben Sie den Namen des Bedieners an.",
    ),
    (
        "Sélectionnez au moins un disque.",
        "Select at least one disk.",
        "Wählen Sie mindestens einen Datenträger aus.",
    ),
    (
        "Génération du certificat PDF en cours…",
        "Generating the PDF certificate…",
        "PDF-Zertifikat wird erzeugt…",
    ),
    ("Échec génération PDF", "PDF generation failed", "PDF-Erzeugung fehlgeschlagen"),
    (
        "Certificat PDF groupé créé ({disks} dans le lot).\n\nFichier :\n{path}\n\nSa version signée (fichier .json, pour une vérification automatique) est enregistrée dans :\n{proofs}",
        "Grouped PDF certificate created ({disks} in the batch).\n\nFile:\n{path}\n\nIts signed version (.json file, for automated verification) is saved in:\n{proofs}",
        "Sammel-PDF-Zertifikat erstellt ({disks} im Los).\n\nDatei:\n{path}\n\nSeine signierte Fassung (.json-Datei, für die automatische Prüfung) wird gespeichert in:\n{proofs}",
    ),
    (
        "Certificat PDF créé ({disks}).\n\nFichier :\n{path}\n\nLa version signée de chaque certificat (fichier .json, pour une vérification automatique) est enregistrée dans :\n{proofs}",
        "PDF certificate created ({disks}).\n\nFile:\n{path}\n\nThe signed version of each certificate (.json file, for automated verification) is saved in:\n{proofs}",
        "PDF-Zertifikat erstellt ({disks}).\n\nDatei:\n{path}\n\nDie signierte Fassung jedes Zertifikats (.json-Datei, für die automatische Prüfung) wird gespeichert in:\n{proofs}",
    ),
    ("Certificat PDF créé", "PDF certificate created", "PDF-Zertifikat erstellt"),
    (
        "Nouvel emplacement des certificats",
        "New location for certificates",
        "Neuer Speicherort der Zertifikate",
    ),
    (
        "Les certificats sont désormais enregistrés dans :\n{new}\n\nCeux produits avant cette version restent dans un dossier caché :\n{old}",
        "Certificates are now saved in:\n{new}\n\nThose produced before this version stay in a hidden folder:\n{old}",
        "Zertifikate werden jetzt hier gespeichert:\n{new}\n\nDie vor dieser Version erstellten bleiben in einem versteckten Ordner:\n{old}",
    ),
    ("Ouvrir l'ancien dossier", "Open the old folder", "Alten Ordner öffnen"),
    ("Ouvrir le dossier", "Open folder", "Ordner öffnen"),
    ("Ouvrir le PDF", "Open PDF", "PDF öffnen"),
    ("Ouverture du PDF", "Opening the PDF", "PDF öffnen"),
    ("{error}\n\nChemin :\n{path}", "{error}\n\nPath:\n{path}", "{error}\n\nPfad:\n{path}"),
    ("Ouverture du dossier", "Opening the folder", "Ordner öffnen"),
    // ── testdisk_ui.rs ──
    ("En cours…", "In progress…", "Läuft…"),
    ("✓ Succès — {summary}", "✓ Success — {summary}", "✓ Erfolg — {summary}"),
    ("⚠ Attention — {summary}", "⚠ Warning — {summary}", "⚠ Achtung — {summary}"),
    ("⏹ Arrêté — {error}", "⏹ Stopped — {error}", "⏹ Gestoppt — {error}"),
    ("! Erreur — {error}", "! Error — {error}", "! Fehler — {error}"),
    ("✓ Succès", "✓ Success", "✓ Erfolg"),
    ("⚠ Attention", "⚠ Warning", "⚠ Achtung"),
    ("! Erreur", "! Error", "! Fehler"),
    ("⏹ Arrêté", "⏹ Stopped", "⏹ Gestoppt"),
    ("Copier les logs", "Copy logs", "Protokolle kopieren"),
    ("Copié !", "Copied!", "Kopiert!"),
    ("Terminé ({count}) :\n{lines}", "Done ({count}):\n{lines}", "Fertig ({count}):\n{lines}"),
    (
        "Erreur — connexion interrompue",
        "Error — connection interrupted",
        "Fehler — Verbindung unterbrochen",
    ),
    ("Validation TestDisk", "TestDisk validation", "TestDisk-Validierung"),
    (
        "Une suppression sécurisée est en cours.\nAttendez la fin avant de lancer TestDisk.",
        "A secure erase is in progress.\nWait for it to finish before running TestDisk.",
        "Ein sicheres Löschen läuft.\nWarten Sie auf das Ende, bevor Sie TestDisk starten.",
    ),
    (
        "TestDisk est absent ou indisponible.\nInstallez : apt install testdisk",
        "TestDisk is missing or unavailable.\nInstall: apt install testdisk",
        "TestDisk fehlt oder ist nicht verfügbar.\nInstallieren: apt install testdisk",
    ),
    (
        "Analyse optionnelle en lecture seule (avant ou après effacement). Ne remplace pas la vérification par relecture du composant système. Cochez les disques à analyser ; le statut et les détails restent dans cette fenêtre.",
        "Optional read-only analysis (before or after erasure). It does not replace the system component's read-back verification. Tick the disks to analyse; status and details stay in this window.",
        "Optionale schreibgeschützte Analyse (vor oder nach der Löschung). Ersetzt nicht die Rücklese-Prüfung der Systemkomponente. Wählen Sie die zu analysierenden Datenträger; Status und Details bleiben in diesem Fenster.",
    ),
    ("Afficher les détails", "Show details", "Details anzeigen"),
    (
        "Aucun disque disponible pour TestDisk.",
        "No disk available for TestDisk.",
        "Kein Datenträger für TestDisk verfügbar.",
    ),
    ("Arrêter", "Stop", "Anhalten"),
    ("Analyse en cours…", "Analysis in progress…", "Analyse läuft…"),
    ("Arrêt en cours…", "Stopping…", "Wird angehalten…"),
    ("Arrêt : {error}", "Stop: {error}", "Stopp: {error}"),
    (
        "Inventaire des disques en cours…",
        "Listing disks…",
        "Datenträger werden erfasst…",
    ),
    (
        "❌ Session administrateur impossible : {error}",
        "❌ Administrator session failed: {error}",
        "❌ Administratorsitzung fehlgeschlagen: {error}",
    ),
    ("Inventaire impossible", "Inventory failed", "Inventar fehlgeschlagen"),
    (
        "⚠ Disque système non identifié : la racine n'a pas pu être rattachée à un disque local (média live ou ZFS). Le disque système n'est protégé que par le verrou exclusif du noyau : vérifiez la sélection avant de lancer un effacement.",
        "⚠ System disk not identified: the root file system could not be traced to a local disk (live media or ZFS). The system disk is protected only by the kernel's exclusive lock: check the selection before starting an erase.",
        "⚠ Systemdatenträger nicht erkannt: Das Wurzeldateisystem konnte keinem lokalen Datenträger zugeordnet werden (Live-Medium oder ZFS). Der Systemdatenträger ist nur durch die exklusive Sperre des Kernels geschützt: Prüfen Sie die Auswahl, bevor Sie ein Löschen starten.",
    ),
    (
        " — zone cachée (HPA/DCO) hors d'atteinte : effacement non certifiable",
        " — hidden area (HPA/DCO) out of reach: erasure cannot be certified",
        " — verborgener Bereich (HPA/DCO) nicht erreichbar: Löschung nicht zertifizierbar",
    ),
    (
        " — zones cachées (HPA/DCO) non contrôlées : le disque refuse leur mesure",
        " — hidden areas (HPA/DCO) not checked: the disk refuses to report them",
        " — verborgene Bereiche (HPA/DCO) nicht geprüft: der Datenträger verweigert ihre Messung",
    ),
    (
        " — autres espaces de noms du contrôleur non couverts",
        " — other namespaces of the controller not covered",
        " — weitere Namespaces des Controllers nicht abgedeckt",
    ),
    ("Succès", "Success", "Erfolg"),
    ("validé", "validated", "validiert"),
    ("arrêté par l'opérateur", "stopped by the operator", "vom Bediener angehalten"),
    (
        "le firmware n'a pas rendu un succès",
        "the firmware did not report success",
        "die Firmware hat keinen Erfolg gemeldet",
    ),
    ("sanitize non achevé", "sanitize not completed", "Sanitize nicht abgeschlossen"),
    ("canari encore lisible", "canary still readable", "Kanarienvogel noch lesbar"),
    ("motif attendu absent", "expected pattern missing", "erwartetes Muster fehlt"),
    ("bloc non remis à zéro", "block not zeroed", "Block nicht genullt"),
    (
        "bloc échantillonné illisible",
        "sampled block unreadable",
        "abgetasteter Block nicht lesbar",
    ),
    (
        "signature résiduelle présente",
        "residual signature present",
        "Restsignatur vorhanden",
    ),
    (
        "mot de passe ATA encore actif",
        "ATA password still active",
        "ATA-Passwort noch aktiv",
    ),
    ("commande non attestée", "command not attested", "Befehl nicht bestätigt"),
    (
        "Étape {n} — {method} ({level}) : {outcome}{criterion}",
        "Step {n} — {method} ({level}): {outcome}{criterion}",
        "Schritt {n} — {method} ({level}): {outcome}{criterion}",
    ),
    (
        "  {checked} blocs relus, {anomalies} anomalie : illisibles {unreadable}, canaris {canaries}, motifs {patterns}, non nuls {nonzero}",
        "  {checked} blocks re-read, {anomalies} anomaly: unreadable {unreadable}, canaries {canaries}, patterns {patterns}, non-zero {nonzero}",
        "  {checked} Blöcke erneut gelesen, {anomalies} Anomalie: unlesbar {unreadable}, Kanarienvögel {canaries}, Muster {patterns}, nicht null {nonzero}",
    ),
    (
        "  {checked} blocs relus, {anomalies} anomalies : illisibles {unreadable}, canaris {canaries}, motifs {patterns}, non nuls {nonzero}",
        "  {checked} blocks re-read, {anomalies} anomalies: unreadable {unreadable}, canaries {canaries}, patterns {patterns}, non-zero {nonzero}",
        "  {checked} Blöcke erneut gelesen, {anomalies} Anomalien: unlesbar {unreadable}, Kanarienvögel {canaries}, Muster {patterns}, nicht null {nonzero}",
    ),
    (
        "  Signatures résiduelles : {list}",
        "  Residual signatures: {list}",
        "  Restsignaturen: {list}",
    ),
    ("Seed de session : {seed}", "Session seed: {seed}", "Sitzungs-Seed: {seed}"),
    (
        "Aucune partition ou structure de disque récupérable détectée.",
        "No recoverable partition or disk structure detected.",
        "Keine wiederherstellbare Partition oder Datenträgerstruktur erkannt.",
    ),
    (
        "TestDisk a détecté une ou plusieurs structures récupérables.",
        "TestDisk detected one or more recoverable structures.",
        "TestDisk hat eine oder mehrere wiederherstellbare Strukturen erkannt.",
    ),
    (
        "Authentification administrateur en cours : patientez avant de relancer cette action.",
        "Administrator authentication in progress: wait before retrying this action.",
        "Administratorauthentifizierung läuft: warten Sie, bevor Sie diese Aktion erneut ausführen.",
    ),
];
