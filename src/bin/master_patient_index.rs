//! Binary entry point for the MPI service.
//!
//! Common commands:
//!   master-patient-index start          # serve HTTP
//!   master-patient-index check          # validate the settings
//!   master-patient-index task           # list tasks
//!   master-patient-index task reindex   # rebuild the search index

use master_patient_index::app::App;

#[tokio::main]
async fn main() -> axa::Result<()> {
    // Before anything reads a setting, so that `.env` applies to all of them.
    dotenvy::dotenv().ok();
    App::run(axa::cli::parse(
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_DESCRIPTION"),
    ))
    .await
}
