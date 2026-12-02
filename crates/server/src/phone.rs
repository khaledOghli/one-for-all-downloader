//! Using the app from a phone in the same network. Off until asked for.
//!
//! The QR code carries a 256-bit key in the address fragment, which browsers do
//! not send. The page trades it for a cookie. Only numeric private addresses are
//! answered, so a website cannot reach this through a name of its own.

use crate::api::{self, Config};
use ofa_core::{Error, Result, Service};
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::sync::{Arc, RwLock};

pub const PORT: u16 = 4871;

/// The secret phones prove they know. Changing it turns every phone away.
#[derive(Debug, Clone)]
pub struct Key(Arc<RwLock<String>>);

impl Key {
    pub fn load(data: &Path) -> Result<Self> {
        let file = data.join("phone-key");
        let known = std::fs::read_to_string(&file).ok().map(|s| s.trim().to_string()).filter(|s| is_key(s));
        let key = match known {
            Some(k) => k,
            None => save(&file)?,
        };
        Ok(Self(Arc::new(RwLock::new(key))))
    }

    pub fn get(&self) -> String {
        self.0.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Turns away every phone that was let in before.
    pub fn renew(&self, data: &Path) -> Result<()> {
        *self.0.write().unwrap_or_else(std::sync::PoisonError::into_inner) = save(&data.join("phone-key"))?;
        Ok(())
    }

    pub fn fits(&self, given: &str) -> bool {
        let want = self.get();
        // Takes equally long however much of it is right.
        given.len() == want.len() && given.bytes().zip(want.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
    }
}

fn is_key(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn save(file: &Path) -> Result<String> {
    let key = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    ofa_core::paths::write_private(file, key.as_bytes())?;
    Ok(key)
}

/// This computer's address in its own network.
pub fn address() -> Option<Ipv4Addr> {
    // Nothing is sent: connecting a datagram socket only picks the way out.
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if ip.is_private() => Some(ip),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Invitation {
    pub url: String,
    /// The QR code: its width in modules and an SVG path that draws it.
    pub size: usize,
    pub path: String,
}

pub fn invite(key: &Key, port: u16) -> Option<Invitation> {
    let url = format!("http://{}:{port}/#/pair/{}", address()?, key.get());
    let code = qrcode::QrCode::with_error_correction_level(&url, qrcode::EcLevel::M).ok()?;
    let size = code.width();
    let dark = code.to_colors().into_iter().enumerate().filter(|(_, c)| *c == qrcode::Color::Dark);
    let path = dark.map(|(i, _)| format!("M{} {}h1v1h-1z", i % size, i / size)).collect();
    Some(Invitation { url, size, path })
}

/// A running doorway for phones. Dropping it closes it.
#[derive(Debug)]
pub struct Door {
    pub port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn open(service: Service, key: Key, port: u16) -> Result<Door> {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
        .await
        .map_err(|_| Error::invalid(format!("Port {port} is already in use, so phones cannot connect")))?;
    let port = listener.local_addr()?.port();
    let app = api::router(service, Config { phone: Some(key), ..Config::default() });
    let task = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await {
            tracing::warn!("phones can no longer connect: {e}");
        }
    });
    Ok(Door { port, task })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_last_until_renewed() {
        let d = tempfile::tempdir().unwrap();
        let k = Key::load(d.path()).unwrap();
        let first = k.get();
        assert!(is_key(&first) && k.fits(&first) && !k.fits("") && !k.fits(&"0".repeat(64)));
        assert_eq!(Key::load(d.path()).unwrap().get(), first);
        k.renew(d.path()).unwrap();
        assert!(!k.fits(&first));
        assert_eq!(Key::load(d.path()).unwrap().get(), k.get());
    }
}
