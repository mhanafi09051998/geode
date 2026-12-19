use std::fmt;
use std::path::PathBuf;

#[derive(Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub pass: String,
    pub from: String,
}

impl fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("pass", &"[redacted]")
            .field("from", &self.from)
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: String,
    pub data_dir: PathBuf,
    pub static_dir: PathBuf,
    pub craft_dir: PathBuf,
    pub default_quota_bytes: u64,
    pub wopi_url: Option<String>,
    pub public_url: String,
    pub smtp: Option<SmtpConfig>,
    pub dev_log_otp: bool,
    pub sso_secret: Option<String>,
    pub sso_domain: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        let env_opt = |k: &str| std::env::var(k).ok().filter(|s| !s.trim().is_empty());
        let bind = env_opt("GEODE_BIND").unwrap_or_else(|| "0.0.0.0:8080".into());
        let data_dir = PathBuf::from(env_opt("GEODE_DATA_DIR").unwrap_or_else(|| "./data".into()));
        let static_dir =
            PathBuf::from(env_opt("GEODE_STATIC_DIR").unwrap_or_else(|| "./web/dist".into()));
        let craft_dir =
            PathBuf::from(env_opt("GEODE_CRAFT_DIR").unwrap_or_else(|| "./apps".into()));
        let quota_mb: u64 = env_opt("GEODE_DEFAULT_QUOTA_MB")
            .and_then(|v| v.parse().ok())
            .unwrap_or(15 * 1024);
        let wopi_url = env_opt("GEODE_WOPI_URL");
        let public_url = env_opt("GEODE_PUBLIC_URL")
            .unwrap_or_else(|| "http://localhost:8080".into())
            .trim_end_matches('/')
            .to_string();
        let smtp_host = env_opt("SMTP_HOST");
        let smtp = smtp_host.map(|host| SmtpConfig {
            host,
            port: env_opt("SMTP_PORT").and_then(|v| v.parse().ok()).unwrap_or(465),
            user: env_opt("SMTP_USER").unwrap_or_default(),
            pass: env_opt("SMTP_PASS").unwrap_or_default(),
            from: env_opt("SMTP_FROM").unwrap_or_else(|| "Geode <noreply@localhost>".into()),
        });
        let dev_log_otp = matches!(
            env_opt("GEODE_DEV_LOG_OTP").as_deref(),
            Some("1") | Some("true") | Some("yes")
        );
        let sso_secret = env_opt("GCLOUD_SSO_SECRET");
        let sso_domain = env_opt("GCLOUD_SSO_DOMAIN");
        Self {
            bind,
            data_dir,
            static_dir,
            craft_dir,
            default_quota_bytes: quota_mb.saturating_mul(1024 * 1024),
            wopi_url,
            public_url,
            smtp,
            dev_log_otp,
            sso_secret,
            sso_domain,
        }
    }
}
