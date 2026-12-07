//! Application graphique d'effacement sécurisé de disques (GTK4).
//!
//! Les opérations privilégiées passent par le daemon `secmet-helper serve`,
//! lancé une seule fois via PolicyKit (voir `helper_client`).

use secmet::app_identity::APP_NAME;
use secmet::migrate;
use secmet::pkexec_gate;
use secmet::ui::SecMetApp;

fn main() {
    migrate::run_user_data_migration();

    // Refus au démarrage : sur la sortie d'erreur pour un lancement en
    // terminal, et dans une fenêtre pour un lancement depuis le menu, où la
    // sortie d'erreur n'est vue de personne (recette 0.6.6, réserve 11).
    if let Err(err) = pkexec_gate::check_pkexec_setuid() {
        let app = SecMetApp::new();
        let message = err.to_string();
        eprintln!("❌ {message}");
        app.run_startup_error(&message);
        std::process::exit(1);
    }

    println!("🚀 Lancement de {APP_NAME}…");
    let app = SecMetApp::new();
    app.run();
}
