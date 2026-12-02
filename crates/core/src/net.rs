//! HTTP clients and the network policy. On a public server the policy keeps
//! visitors from using us to reach private machines (SSRF): native requests go
//! through a filtering resolver, and child processes through [`GuardProxy`].

use crate::{Error, Result};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::{Host, Url};

/// How the app names itself when it fetches a file someone linked to directly. Some
/// servers refuse a request that says it is Chrome but does not behave like Chrome.
pub const APP_AGENT: &str = concat!("OneForAll/", env!("CARGO_PKG_VERSION"));

/// For pages, and for files found inside a page on its behalf.
pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Any,
    PublicOnly,
}

impl Policy {
    pub fn allows(self, ip: IpAddr) -> bool {
        self == Self::Any || is_public(ip)
    }

    /// Accepts only http(s) URLs whose literal address, if any, is allowed.
    pub fn check_url(self, url: &Url) -> Result<()> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::invalid("Only http and https links can be downloaded"));
        }
        let ip = match url.host() {
            Some(Host::Ipv4(ip)) => IpAddr::V4(ip),
            Some(Host::Ipv6(ip)) => IpAddr::V6(ip),
            Some(Host::Domain(_)) => return Ok(()),
            None => return Err(Error::invalid("That link has no website in it")),
        };
        if self.allows(ip) { Ok(()) } else { Err(Error::Blocked) }
    }
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => public_v6(ip),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19)))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    // Only global unicast, minus ranges that tunnel to or stand for IPv4
    // (6to4, Teredo, NAT64 is outside 2000::/3) and documentation space.
    (s[0] & 0xe000) == 0x2000 && s[0] != 0x2002 && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0x0db8)) && !(s[0] == 0x3fff && s[1] < 0x1000)
}

async fn lookup(policy: Policy, host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
    let all: Vec<_> = tokio::net::lookup_host((host, port)).await?.collect();
    let allowed: Vec<_> = all.into_iter().filter(|a| policy.allows(a.ip())).collect();
    if allowed.is_empty() {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "address not allowed"));
    }
    Ok(allowed)
}

struct PolicyResolver(Policy);

impl Resolve for PolicyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.0;
        Box::pin(async move {
            let addrs = lookup(policy, name.as_str(), 0).await?;
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

#[derive(Clone)]
pub struct Clients {
    pub policy: Policy,
    /// For pages: follows compression.
    pub page: reqwest::Client,
    /// For files: bytes exactly as stored, so ranges line up.
    pub file: reqwest::Client,
}

impl Clients {
    pub fn new(policy: Policy, proxy: Option<&str>) -> Result<Self> {
        let build = || -> Result<reqwest::ClientBuilder> {
            let mut b = reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(45))
                .dns_resolver(Arc::new(PolicyResolver(policy)))
                .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                    if attempt.previous().len() > 10 {
                        attempt.error("too many redirects")
                    } else if policy.check_url(attempt.url()).is_err() {
                        attempt.error("redirected to an address that is not allowed")
                    } else {
                        attempt.follow()
                    }
                }));
            b = match proxy {
                Some(p) => b.proxy(reqwest::Proxy::all(p)?),
                // A system proxy would resolve names itself and skip the policy.
                None if policy == Policy::PublicOnly => b.no_proxy(),
                None => b,
            };
            Ok(b)
        };
        Ok(Self { policy, page: build()?.timeout(Duration::from_secs(30)).build()?, file: build()?.no_gzip().no_brotli().build()? })
    }
}

/// A loopback forward proxy that applies the policy to every connection, so
/// yt-dlp and ffmpeg cannot be steered to private addresses by redirects,
/// manifests or DNS.
#[derive(Debug)]
pub struct GuardProxy {
    pub addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for GuardProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl GuardProxy {
    pub async fn start(policy: Policy) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        let task = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        tokio::spawn(async move {
                            if let Err(e) = proxy_connection(stream, policy).await {
                                tracing::debug!("guard proxy: {e}");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!("guard proxy accept: {e}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        });
        Ok(Self { addr, task })
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

async fn proxy_connection(mut client: TcpStream, policy: Policy) -> std::io::Result<()> {
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, m.to_string());
    let mut buf = Vec::with_capacity(2048);
    let head_end = loop {
        let n = tokio::time::timeout(Duration::from_secs(15), client.read_buf(&mut buf)).await??;
        if n == 0 {
            return Ok(());
        }
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 64 * 1024 {
            return Err(bad("request head too large"));
        }
    };
    let rest = buf.split_off(head_end);
    let head = String::from_utf8(buf).map_err(|_| bad("head is not text"))?;
    let (line, headers) = head.split_once("\r\n").ok_or_else(|| bad("no request line"))?;
    let mut parts = line.split(' ');
    let (method, target) = (parts.next().unwrap_or_default(), parts.next().ok_or_else(|| bad("no target"))?);

    let connect = method == "CONNECT";
    let url = if connect { Url::parse(&format!("https://{target}")) } else { Url::parse(target) }.map_err(|_| bad("bad target"))?;
    let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']).to_string();
    let port = url.port_or_known_default().unwrap_or(443);

    let upstream = async {
        let addrs = lookup(policy, &host, port).await?;
        tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(&addrs[..])).await?
    };
    let mut upstream = match upstream.await {
        Ok(s) => s,
        Err(e) => {
            let status = if e.kind() == std::io::ErrorKind::PermissionDenied { "403 Forbidden" } else { "502 Bad Gateway" };
            let reply = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return client.write_all(reply.as_bytes()).await;
        }
    };

    if connect {
        client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await?;
    } else {
        // Origin-form, and one request per connection: a kept-alive connection
        // could otherwise carry a second request meant for another host.
        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        let mut out = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        for h in headers.split("\r\n").filter(|h| !h.is_empty()) {
            let name = h.split(':').next().unwrap_or_default().trim().to_ascii_lowercase();
            if !matches!(name.as_str(), "connection" | "proxy-connection" | "proxy-authorization") {
                out.push_str(h);
                out.push_str("\r\n");
            }
        }
        out.push_str("\r\n");
        upstream.write_all(out.as_bytes()).await?;
    }
    upstream.write_all(&rest).await?;
    tokio::io::copy_bidirectional(&mut client, &mut upstream).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_ranges_are_refused() {
        for bad in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
            "2001:db8::1",
        ] {
            assert!(!is_public(bad.parse().unwrap()), "{bad}");
        }
        for good in ["1.1.1.1", "8.8.8.8", "2606:4700::1111"] {
            assert!(is_public(good.parse().unwrap()), "{good}");
        }
    }

    #[test]
    fn url_tricks_are_refused() {
        for bad in ["http://127.1/", "http://2130706433/", "http://0x7f.1/", "http://[::1]/", "http://[::ffff:7f00:1]/"] {
            assert!(Policy::PublicOnly.check_url(&Url::parse(bad).unwrap()).is_err(), "{bad}");
        }
        for bad in ["file:///etc/passwd", "ftp://example.com/x", "data:text/plain,x"] {
            assert!(Policy::Any.check_url(&Url::parse(bad).unwrap()).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn guard_proxy_blocks_loopback_and_passes_allowed() {
        let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = target.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = target.accept().await {
                let mut b = [0; 1024];
                let _ = s.read(&mut b).await;
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi").await;
            }
        });
        for (policy, want) in [(Policy::PublicOnly, 403), (Policy::Any, 200)] {
            let guard = GuardProxy::start(policy).await.unwrap();
            for host in ["127.0.0.1", "localhost"] {
                let c = reqwest::Client::builder().proxy(reqwest::Proxy::all(guard.url()).unwrap()).build().unwrap();
                let r = c.get(format!("http://{host}:{port}/")).send().await.unwrap();
                assert_eq!(r.status().as_u16(), want, "{policy:?} {host}");
            }
            let mut s = TcpStream::connect(guard.addr).await.unwrap();
            s.write_all(format!("CONNECT localhost:{port} HTTP/1.1\r\n\r\n").as_bytes()).await.unwrap();
            let mut b = [0; 64];
            let n = s.read(&mut b).await.unwrap();
            assert!(String::from_utf8_lossy(&b[..n]).contains(&want.to_string()));
        }
    }

    #[tokio::test]
    async fn client_resolver_refuses_names_that_point_inside() {
        let c = Clients::new(Policy::PublicOnly, None).unwrap();
        assert!(c.file.get("http://localhost:9/").send().await.is_err());
    }
}
