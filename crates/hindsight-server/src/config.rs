//! Server configuration, read from environment variables (see `.env.example`).

use std::net::SocketAddr;

use anyhow::{Context, Result};

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
    /// Public base URL of this server, used to build OAuth redirect and device URLs.
    pub public_url: String,
    pub hca_base_url: String,
    pub hca_client_id: String,
    pub hca_client_secret: String,
    /// Secret used to derive the cookie encryption key.
    pub session_secret: String,
    /// Object storage for evidence (not wired up yet).
    pub object_store_bucket: Option<String>,
    pub object_store_endpoint: Option<String>,
}

fn opt(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let database_url = opt("DATABASE_URL").context("DATABASE_URL is required")?;
        let bind_addr = opt("BIND_ADDR")
            .unwrap_or_else(|| "0.0.0.0:8080".into())
            .parse()
            .context("BIND_ADDR must look like 0.0.0.0:8080")?;
        let public_url = opt("PUBLIC_URL")
            .unwrap_or_else(|| "http://localhost:8080".into())
            .trim_end_matches('/')
            .to_string();

        let session_secret = match opt("SESSION_SECRET") {
            Some(s) if s.len() >= 32 => s,
            Some(_) => anyhow::bail!("SESSION_SECRET must be at least 32 characters"),
            None => {
                // Dev convenience only: sessions are invalidated on every restart.
                tracing::warn!("SESSION_SECRET not set; using a random one (dev only)");
                let mut b = [0u8; 32];
                rand::fill(&mut b);
                hex::encode(b)
            }
        };

        Ok(Config {
            database_url,
            bind_addr,
            public_url,
            hca_base_url: opt("HCA_BASE_URL")
                .unwrap_or_else(|| "https://auth.hackclub.com".into())
                .trim_end_matches('/')
                .to_string(),
            hca_client_id: opt("HCA_CLIENT_ID").unwrap_or_default(),
            hca_client_secret: opt("HCA_CLIENT_SECRET").unwrap_or_default(),
            session_secret,
            object_store_bucket: opt("OBJECT_STORE_BUCKET"),
            object_store_endpoint: opt("OBJECT_STORE_ENDPOINT"),
        })
    }

    pub fn hca_configured(&self) -> bool {
        !self.hca_client_id.is_empty() && !self.hca_client_secret.is_empty()
    }

    pub fn secure_cookies(&self) -> bool {
        self.public_url.starts_with("https://")
    }

    pub fn redirect_uri(&self) -> String {
        format!("{}/auth/callback", self.public_url)
    }

    /// For tests and local tooling.
    pub fn for_tests(database_url: String) -> Self {
        Config {
            database_url,
            bind_addr: "127.0.0.1:0".parse().unwrap_or_else(|_| unreachable!()),
            public_url: "http://localhost:8080".into(),
            hca_base_url: "https://auth.hackclub.com".into(),
            hca_client_id: String::new(),
            hca_client_secret: String::new(),
            session_secret: "test-secret-test-secret-test-secret-123".into(),
            object_store_bucket: None,
            object_store_endpoint: None,
        }
    }
}
