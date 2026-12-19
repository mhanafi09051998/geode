//! Passwordless Email OTP delivery via SMTP (implicit TLS on 465, STARTTLS on 587).
use crate::config::Config;
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use std::time::Duration;

#[allow(clippy::large_enum_variant)]
pub enum Mailer {
    Smtp {
        transport: AsyncSmtpTransport<Tokio1Executor>,
        from: Mailbox,
        public_url: String,
    },
    DevLog,
    Disabled,
    #[cfg(test)]
    Capture(std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>),
}

impl Mailer {
    pub fn from_config(cfg: &Config) -> anyhow::Result<Self> {
        match &cfg.smtp {
            Some(s) => {
                let builder = if s.port == 587 {
                    AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&s.host)?
                } else {
                    AsyncSmtpTransport::<Tokio1Executor>::relay(&s.host)?
                };
                let mut t = builder.port(s.port).timeout(Some(Duration::from_secs(20)));
                if !s.user.is_empty() {
                    t = t.credentials(Credentials::new(s.user.clone(), s.pass.clone()));
                }
                Ok(Self::Smtp {
                    transport: t.build(),
                    from: s.from.parse()?,
                    public_url: cfg.public_url.clone(),
                })
            }
            None if cfg.dev_log_otp => Ok(Self::DevLog),
            None => Ok(Self::Disabled),
        }
    }

    pub fn is_smtp(&self) -> bool {
        matches!(self, Self::Smtp { .. })
    }

    pub fn is_dev_log(&self) -> bool {
        matches!(self, Self::DevLog)
    }

    pub fn ready(&self) -> bool {
        !matches!(self, Self::Disabled)
    }

    pub async fn send_otp(&self, to: &str, code: &str) -> anyhow::Result<()> {
        match self {
            Self::Smtp { transport, from, public_url } => {
                let (plain, html) = otp_body(code, public_url);
                let msg = Message::builder()
                    .message_id(Some(message_id(from.email.domain())?))
                    .from(from.clone())
                    .to(to.parse()?)
                    .subject(format!("Geode sign-in code: {code}"))
                    .multipart(MultiPart::alternative_plain_html(plain, html))?;
                transport.send(msg).await?;
                Ok(())
            }
            Self::DevLog => {
                tracing::warn!(to, code, "GEODE_DEV_LOG_OTP active: OTP email skipped");
                Ok(())
            }
            Self::Disabled => anyhow::bail!("SMTP is not configured on this server"),
            #[cfg(test)]
            Self::Capture(buf) => {
                buf.lock().unwrap_or_else(|e| e.into_inner()).push((to.to_string(), code.to_string()));
                Ok(())
            }
        }
    }
}

fn otp_body(code: &str, public_url: &str) -> (String, String) {
    let plain = format!(
        "Hello,\n\nUse this 6-digit verification code to sign in to Geode:\n\n{code}\n\n\
         This code expires in 10 minutes. Do not share it with anyone.\n\
         If you did not request this code, you can safely ignore this email.\n\nGeode\n{public_url}\n"
    );
    let html = format!(
        "<!DOCTYPE html><html lang=\"en\"><body style=\"margin:0;padding:24px;background:#f0f4f9;\
         font-family:Inter,Arial,sans-serif;color:#1f1f1f\"><div style=\"max-width:440px;margin:0 auto;\
         background:#ffffff;border-radius:16px;padding:32px;border:1px solid #e0e3e7\">\
         <p style=\"margin:0 0 8px;font-size:18px;font-weight:600;color:#0b57d0\">Geode</p>\
         <p style=\"margin:0 0 18px;font-size:14px;line-height:22px;color:#444746\">\
         Use this 6-digit code to sign in. No password or separate signup is needed.</p>\
         <div style=\"margin:0 0 20px;padding:16px;background:#f0f4f9;border-radius:12px;\
         text-align:center;font-size:32px;letter-spacing:8px;font-weight:700;color:#0b57d0\">{code}</div>\
         <p style=\"margin:0 0 8px;font-size:13px;color:#5f6368\">Expires in 10 minutes. Do not share this code.</p>\
         <p style=\"margin:0;font-size:13px;color:#5f6368\">If you did not request this email, ignore it.</p>\
         </div><p style=\"text-align:center;font-size:12px;color:#5f6368;margin-top:16px\">{public_url}</p></body></html>"
    );
    (plain, html)
}

fn message_id(domain: &str) -> anyhow::Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("getrandom: {e}"))?;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!("<{hex}@{domain}>"))
}
