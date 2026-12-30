//! Configuration management for the MPI system

use serde::{Deserialize, Serialize};

/// Main configuration structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Server configuration
    pub server: ServerConfig,

    /// Database configuration
    pub database: DatabaseConfig,

    /// Search configuration
    pub search: SearchConfig,

    /// Matching configuration
    pub matching: MatchingConfig,

    /// Observability configuration
    pub observability: ObservabilityConfig,

    /// Streaming configuration
    pub streaming: StreamingConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub grpc_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseConfig {
    pub url: String,
    pub max_connections: u32,
    pub min_connections: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchConfig {
    pub index_path: String,
    pub cache_size_mb: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchingConfig {
    pub threshold_score: f64,
    pub exact_match_score: f64,
    pub fuzzy_match_score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservabilityConfig {
    pub service_name: String,
    pub otlp_endpoint: String,
    pub log_level: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamingConfig {
    pub broker_url: String,
    pub topic: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: ServerConfig {
                host: "0.0.0.0".to_string(),
                port: 8080,
                grpc_port: 50051,
            },
            database: DatabaseConfig {
                url: "postgres://localhost/master_patient_index".to_string(),
                max_connections: 10,
                min_connections: 2,
            },
            search: SearchConfig {
                index_path: "./data/search_index".to_string(),
                cache_size_mb: 512,
            },
            matching: MatchingConfig {
                threshold_score: 0.85,
                exact_match_score: 1.0,
                fuzzy_match_score: 0.8,
            },
            observability: ObservabilityConfig {
                service_name: "master-patient-index".to_string(),
                otlp_endpoint: "http://localhost:4317".to_string(),
                log_level: "info".to_string(),
            },
            streaming: StreamingConfig {
                broker_url: "localhost:9003".to_string(),
                topic: "patient-events".to_string(),
            },
        }
    }
}

impl Config {
    /// Load configuration from environment variables
    pub fn from_env() -> crate::Result<Self> {
        dotenvy::dotenv().ok();
        Self::from_vars(|name| std::env::var(name).ok())
    }

    /// Defaults, replaced by each variable that `var` returns. A value that does
    /// not parse is an error.
    fn from_vars(var: impl Fn(&str) -> Option<String>) -> crate::Result<Self> {
        fn set<T: std::str::FromStr>(
            var: &impl Fn(&str) -> Option<String>,
            name: &str,
            field: &mut T,
        ) -> crate::Result<()> {
            if let Some(value) = var(name) {
                *field = value
                    .parse()
                    .map_err(|_| crate::Error::Config(format!("{name} is not valid: {value:?}")))?;
            }
            Ok(())
        }

        let mut config = Self::default();
        set(&var, "SERVER_HOST", &mut config.server.host)?;
        set(&var, "SERVER_PORT", &mut config.server.port)?;
        set(&var, "GRPC_PORT", &mut config.server.grpc_port)?;
        set(&var, "DATABASE_URL", &mut config.database.url)?;
        set(
            &var,
            "DATABASE_MAX_CONNECTIONS",
            &mut config.database.max_connections,
        )?;
        set(
            &var,
            "DATABASE_MIN_CONNECTIONS",
            &mut config.database.min_connections,
        )?;
        set(&var, "SEARCH_INDEX_PATH", &mut config.search.index_path)?;
        set(
            &var,
            "SEARCH_CACHE_SIZE_MB",
            &mut config.search.cache_size_mb,
        )?;
        set(
            &var,
            "MATCHING_THRESHOLD_SCORE",
            &mut config.matching.threshold_score,
        )?;
        set(
            &var,
            "MATCHING_EXACT_MATCH_SCORE",
            &mut config.matching.exact_match_score,
        )?;
        set(
            &var,
            "MATCHING_FUZZY_MATCH_SCORE",
            &mut config.matching.fuzzy_match_score,
        )?;
        set(
            &var,
            "OTLP_SERVICE_NAME",
            &mut config.observability.service_name,
        )?;
        set(
            &var,
            "OTLP_ENDPOINT",
            &mut config.observability.otlp_endpoint,
        )?;
        set(&var, "LOG_LEVEL", &mut config.observability.log_level)?;
        set(&var, "FLUVIO_BROKER_URL", &mut config.streaming.broker_url)?;
        set(&var, "FLUVIO_TOPIC", &mut config.streaming.topic)?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn variables_replace_the_defaults() {
        let config = Config::from_vars(|name| match name {
            "DATABASE_URL" => Some("postgres://db/example".to_string()),
            "SERVER_PORT" => Some("9000".to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(config.database.url, "postgres://db/example");
        assert_eq!(config.server.port, 9000);
        assert_eq!(config.server.host, "0.0.0.0");
    }

    #[test]
    fn a_value_that_does_not_parse_is_an_error() {
        let result = Config::from_vars(|name| (name == "SERVER_PORT").then(|| "x".to_string()));
        assert!(result.is_err());
    }
}
