//! Application wiring: settings, routes, tasks, and the command line, on Axa.

use std::sync::Arc;

use axa::{
    AppContext, Environment, Error as AppError, Result as AppResult,
    cli::{Cli, Command},
    config::{Config as ServiceConfig, Defaults},
    routes::AppRoutes,
    server,
    task::Tasks,
};
use axum::Router;

use crate::api::rest::{AppState, create_router as create_api_router};
use crate::config::Config as MpiConfig;
use crate::db::{AuditLogRepository, PatientRepository, SeaOrmPatientRepository};
use crate::matching::{PatientMatcher, ProbabilisticMatcher};
use crate::search::SearchEngine;
use crate::streaming::{EventProducer, InMemoryEventPublisher};
use crate::web;

/// Our own names for settings that Axa reads under other names.
const ALIASES: &[(&str, &str)] = &[
    ("DB_URL", "DATABASE_URL"),
    ("DB_MAX_CONNECTIONS", "DATABASE_MAX_CONNECTIONS"),
    ("DB_MIN_CONNECTIONS", "DATABASE_MIN_CONNECTIONS"),
    ("BINDING", "SERVER_HOST"),
    ("PORT", "SERVER_PORT"),
];

/// Look up one of Axa's settings through `var`, falling back to this service's
/// name for it.
pub fn setting(name: &str, var: impl Fn(&str) -> Option<String>) -> Option<String> {
    // Axa refuses a production boot that still sets `DATABASE_URL`, a name it
    // no longer reads itself. Here it is read as `DB_URL`, so hide it.
    if name == "DATABASE_URL" {
        return None;
    }
    let own = var(name).filter(|value| !value.trim().is_empty());
    // `DB_URL_FILE` names the database too, so it stops the fallback.
    if own.is_some() || (name == "DB_URL" && var("DB_URL_FILE").is_some()) {
        return own;
    }
    ALIASES
        .iter()
        .find(|(axa, _)| *axa == name)
        .and_then(|(_, ours)| var(ours))
}

fn lookup(name: &str) -> Option<String> {
    setting(name, |name| std::env::var(name).ok())
}

/// Axa's defaults for this service.
pub fn defaults() -> Defaults {
    Defaults {
        database: "mpi",
        port: 8080,
        ..Defaults::default()
    }
}

/// The application.
pub struct App;

impl App {
    /// Connect to the database and build the context that routes and tasks share.
    pub async fn context(environment: Environment, config: ServiceConfig) -> AppResult<AppContext> {
        let db = axa::db::connect(&config.database).await?;
        Ok(AppContext::new(environment, db, config))
    }

    /// Every route, the REST API and the web UI, inside Axa's middleware.
    pub fn router(ctx: &AppContext) -> AppResult<Router> {
        let services = AppServices::build(ctx)?;

        // Health probes: `/_health/live`, `/_health/ready`, `/_health/startup`.
        let router = AppRoutes::with_default_routes()
            .into_router(ctx.clone())
            .merge(create_api_router(services.api_state()))
            .merge(web::router(services.web_state()?));

        axa::middleware::apply(router, &ctx.config.http)
    }

    /// The tasks that `task <name>` can run.
    pub fn tasks() -> Tasks {
        let mut tasks = Tasks::default();
        tasks.register(crate::tasks::ReindexTask);
        tasks
    }

    /// Carry out one command line.
    pub async fn run(cli: Cli) -> AppResult<()> {
        let environment = cli.environment();
        // `check` and `health` connect to nothing, so they work with the
        // database down.
        if let Some(answered) = axa::cli::answer_from(&cli, &environment, &defaults(), lookup).await
        {
            return answered;
        }
        match &cli.command {
            Command::Db { .. } => {
                return Err(AppError::string(
                    "the schema is the SQL files under migrations/: apply them with psql",
                ));
            }
            Command::Start { worker: true, .. } => {
                return Err(AppError::string("this service has no background jobs"));
            }
            _ => {}
        }

        let config = cli.config_from_lookup(&environment, &defaults(), lookup)?;
        axa::logger::init(env!("CARGO_CRATE_NAME"), &config.logger);
        let ctx = Self::context(environment, config).await?;

        match cli.command {
            Command::Start { .. } => {
                let router = Self::router(&ctx)?;
                server::serve(router, &ctx.config.server).await
            }
            Command::Task { name, params } => {
                Self::tasks()
                    .run_or_list(name.as_deref(), &ctx, &params)
                    .await
            }
            // Answered or refused above.
            Command::Db { .. } | Command::Check | Command::Health { .. } => Ok(()),
        }
    }
}

/// Bundle of shared services used by both the REST API and the HTML web UI.
struct AppServices {
    db: sea_orm::DatabaseConnection,
    patient_repository: Arc<dyn PatientRepository>,
    event_publisher: Arc<dyn EventProducer>,
    audit_log: Arc<AuditLogRepository>,
    search_engine: Arc<SearchEngine>,
    matcher: Arc<dyn PatientMatcher>,
    config: Arc<MpiConfig>,
}

impl AppServices {
    fn build(ctx: &AppContext) -> AppResult<Self> {
        let mpi_config = MpiConfig::from_env()
            .map_err(|e| AppError::string(&format!("config load failed: {e}")))?;

        let search_engine = Arc::new(
            SearchEngine::new(&mpi_config.search.index_path)
                .map_err(|e| AppError::string(&format!("search engine init failed: {e}")))?,
        );

        let matcher: Arc<dyn PatientMatcher> =
            Arc::new(ProbabilisticMatcher::new(mpi_config.matching.clone()));

        let event_publisher: Arc<dyn EventProducer> = Arc::new(InMemoryEventPublisher::new());
        let audit_log = Arc::new(AuditLogRepository::new(ctx.db.clone()));
        let patient_repository: Arc<dyn PatientRepository> = Arc::new(
            SeaOrmPatientRepository::new(ctx.db.clone())
                .with_event_publisher(event_publisher.clone())
                .with_audit_log(audit_log.clone()),
        );

        Ok(Self {
            db: ctx.db.clone(),
            patient_repository,
            event_publisher,
            audit_log,
            search_engine,
            matcher,
            config: Arc::new(mpi_config),
        })
    }

    fn api_state(&self) -> AppState {
        AppState {
            db: self.db.clone(),
            patient_repository: self.patient_repository.clone(),
            event_publisher: self.event_publisher.clone(),
            audit_log: self.audit_log.clone(),
            search_engine: self.search_engine.clone(),
            matcher: self.matcher.clone(),
            config: self.config.clone(),
        }
    }

    fn web_state(&self) -> AppResult<web::WebState> {
        let views = web::load_views()
            .map_err(|e| AppError::string(&format!("Tera view init failed: {e}")))?;
        Ok(web::WebState {
            patient_repository: self.patient_repository.clone(),
            search_engine: self.search_engine.clone(),
            matcher: self.matcher.clone(),
            views: Arc::new(views),
        })
    }
}

#[cfg(test)]
mod tests {
    use axa::{Environment, config::Config as ServiceConfig};

    use super::{defaults, setting};

    fn config(environment: &Environment, vars: &[(&str, &str)]) -> axa::Result<ServiceConfig> {
        ServiceConfig::from_lookup(environment, &defaults(), |name| {
            setting(name, |name| {
                vars.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_string())
            })
        })
    }

    #[test]
    fn the_names_this_service_has_always_read_still_work() {
        let config = config(
            &Environment::Production,
            &[
                ("DATABASE_URL", "postgres://u:p@db/mpi?sslmode=require"),
                ("DATABASE_MAX_CONNECTIONS", "7"),
                ("SERVER_HOST", "127.0.0.1"),
                ("SERVER_PORT", "9000"),
            ],
        )
        .unwrap();
        assert_eq!(config.database.uri, "postgres://u:p@db/mpi?sslmode=require");
        assert_eq!(config.database.max_connections, 7);
        assert_eq!(config.server.binding, "127.0.0.1");
        assert_eq!(config.server.port, 9000);
    }

    #[test]
    fn the_axa_name_wins() {
        let config = config(
            &Environment::Development,
            &[("PORT", "9001"), ("SERVER_PORT", "9000")],
        )
        .unwrap();
        assert_eq!(config.server.port, 9001);
    }

    #[test]
    fn production_refuses_to_guess_a_database() {
        assert!(config(&Environment::Production, &[]).is_err());
    }
}
