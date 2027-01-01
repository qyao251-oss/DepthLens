//! Isolate managed-network settings to OKX public market data.
//! Never relax hostname checks, switch regions, or retry a failed proxy directly.
use super::{AdapterError, okx_endpoints};
use crate::adapter::{
    proxy::{Proxy, ProxyStream, http_proxy},
    ws::{TLS_CONNECTOR, WsTransport},
};
use std::{env, path::Path, sync::Arc, time::Duration};
use tokio_rustls::{
    TlsConnector,
    rustls::{
        ClientConfig, RootCertStore,
        pki_types::{CertificateDer, pem::PemObject},
    },
};

#[derive(Clone)]
pub(in crate::adapter) struct OkxTransport {
    pub(super) proxy: Option<Proxy>,
    pub(super) tls: TlsConnector,
}

impl Default for OkxTransport {
    fn default() -> Self {
        Self {
            proxy: None,
            tls: TLS_CONNECTOR.clone(),
        }
    }
}

fn invalid(message: &str) -> AdapterError {
    AdapterError::InvalidRequest(message.to_owned())
}

fn explicit_proxy(value: &str) -> Result<Proxy, AdapterError> {
    // Keep credentials out of environment settings, error messages and diagnostic logs.
    let error = || {
        invalid(
            "DEPTHLENS_OKX_PROXY must be a proxy URL without credentials, path, query or fragment",
        )
    };
    let url = url::Url::parse(value).map_err(|_| error())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.path(), "" | "/")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(error());
    }
    Proxy::try_from_url(&url).map_err(|_| error())
}

fn trusted_config(pem: &[u8]) -> Result<ClientConfig, AdapterError> {
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut added = false;
    for item in CertificateDer::pem_slice_iter(pem) {
        let cert = item.map_err(|_| invalid("Invalid PEM in DEPTHLENS_OKX_CA_PEM"))?;
        roots
            .add(cert)
            .map_err(|_| invalid("Invalid certificate in DEPTHLENS_OKX_CA_PEM"))?;
        added = true;
    }
    if !added {
        return Err(invalid("No certificates in DEPTHLENS_OKX_CA_PEM"));
    }
    Ok(ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth())
}

impl OkxTransport {
    pub(in crate::adapter) fn configure(
        desktop: Option<&reqwest::Client>,
        saved_proxy: Option<&Proxy>,
    ) -> Result<(reqwest::Client, Self), AdapterError> {
        let proxy = env::var_os("DEPTHLENS_OKX_PROXY");
        let ca = env::var_os("DEPTHLENS_OKX_CA_PEM");
        Self::build(
            desktop,
            saved_proxy,
            proxy
                .as_deref()
                .map(|s| {
                    s.to_str()
                        .ok_or_else(|| invalid("Invalid DEPTHLENS_OKX_PROXY"))
                })
                .transpose()?,
            ca.as_deref().map(Path::new),
        )
    }

    fn build(
        desktop: Option<&reqwest::Client>,
        saved_proxy: Option<&Proxy>,
        proxy_url: Option<&str>,
        ca: Option<&Path>,
    ) -> Result<(reqwest::Client, Self), AdapterError> {
        let proxy = proxy_url
            .map(explicit_proxy)
            .transpose()?
            .or_else(|| saved_proxy.cloned());
        let mut transport = Self {
            proxy,
            ..Default::default()
        };
        if let Some(client) = desktop
            && ca.is_none()
            && proxy_url.is_none()
        {
            return Ok((client.clone(), transport));
        }
        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(if desktop.is_some() { 30 } else { 12 }))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("DepthLens/", env!("CARGO_PKG_VERSION")));
        if let Some(path) = ca {
            let pem =
                std::fs::read(path).map_err(|_| invalid("Cannot read DEPTHLENS_OKX_CA_PEM"))?;
            let config = trusted_config(&pem)?;
            builder = builder.use_preconfigured_tls(config.clone());
            transport.tls = TlsConnector::from(Arc::new(config));
        }
        if let Some(proxy) = transport.proxy.as_ref() {
            builder =
                builder.proxy(http_proxy(proxy).map_err(|_| invalid("Invalid OKX HTTP proxy"))?);
        }
        Ok((builder.build()?, transport))
    }

    pub(super) async fn check_tls(&self) -> Result<(), AdapterError> {
        let host = okx_endpoints().ws;
        let stream = ProxyStream::connect_tcp_with_tls(host, 443, self.proxy.as_ref(), &self.tls)
            .await
            .map_err(|e| AdapterError::WebsocketError(format!("TCP/tunnel {host}: {e}")))?;
        tokio::time::timeout(
            Duration::from_secs(10),
            WsTransport::upgrade_to_tls(stream, host, &self.tls),
        )
        .await
        .map_err(|_| AdapterError::WebsocketError(format!("TLS timeout: {host}")))?
        .map_err(|e| AdapterError::WebsocketError(format!("TLS {host}: {e}")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_invalid_proxy_without_echoing_credentials() {
        for raw in [
            "",
            "localhost:3128",
            "http://host:0",
            "http://user:secret@host:80/",
            "ftp://host:21",
            "https://host:8080/path",
            "http://host:80/?x=secret",
            "socks5h://host:1080#secret",
        ] {
            let error = explicit_proxy(raw).unwrap_err().to_string();
            assert!(error.contains("DEPTHLENS_OKX_PROXY"));
            assert!(!error.contains("secret"));
        }
    }

    #[test]
    fn bad_trust_input_never_silently_uses_the_default_client() {
        for pem in [
            &b""[..],
            b"not a certificate",
            b"-----BEGIN CERTIFICATE-----\nZm9v\n-----END CERTIFICATE-----\n",
        ] {
            assert!(trusted_config(pem).is_err());
        }
        assert!(
            OkxTransport::build(
                Some(&reqwest::Client::new()),
                None,
                None,
                Some(Path::new(""))
            )
            .is_err()
        );
    }

    #[test]
    fn default_desktop_route_and_explicit_override_remain_separate() {
        let saved = explicit_proxy("http://127.0.0.1:8000").unwrap();
        let http = reqwest::Client::new();
        let (_, desktop) = OkxTransport::build(Some(&http), Some(&saved), None, None).unwrap();
        let (_, override_route) = OkxTransport::build(
            Some(&http),
            Some(&saved),
            Some("socks5h://localhost:9080"),
            None,
        )
        .unwrap();
        assert_eq!(desktop.proxy, Some(saved));
        assert_eq!(override_route.proxy.unwrap().port(), 9080);
        let (_, diagnostic) = OkxTransport::build(None, None, None, None).unwrap();
        assert!(diagnostic.proxy.is_none());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn rest_and_socket_both_use_the_configured_tunnel_and_stop_on_rejection() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = format!("http://{}", listener.local_addr().unwrap());
        let (client, transport) = OkxTransport::build(None, None, Some(&proxy), None).unwrap();
        let server = async {
            for host in ["rest.invalid", okx_endpoints().ws] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut headers = vec![];
                while !headers.ends_with(b"\r\n\r\n") {
                    assert!(headers.len() < 4096);
                    headers.push(stream.read_u8().await.unwrap());
                }
                assert!(headers.starts_with(format!("CONNECT {host}:443 HTTP/1.1\r\n").as_bytes()));
                stream
                    .write_all(
                        b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n",
                    )
                    .await
                    .unwrap();
            }
        };
        let clients = async {
            assert!(client.get("https://rest.invalid/").send().await.is_err());
            assert!(
                transport
                    .check_tls()
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("407")
            );
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(server, clients);
        })
        .await
        .expect("both clients must reach the local proxy");
    }
}
