//! The proxy the system asks programs to use for HTTPS. The environment
//! (`HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`) and, on Windows, the Internet
//! Options proxy are read by the HTTP client itself; this adds the proxy set
//! in macOS System Settings, which apps opened from the Dock never see in
//! their environment. Automatic configuration (PAC) is not read, and neither
//! is the bypass list: online actions only reach public services.

/// An HTTPS proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemProxy {
    pub host: String,
    pub port: u16,
}

/// The HTTPS proxy macOS System Settings names, if one is on.
#[cfg(target_os = "macos")]
pub fn system_proxy() -> Option<SystemProxy> {
    use system_configuration::core_foundation::number::CFNumber;
    use system_configuration::core_foundation::string::CFString;
    use system_configuration::dynamic_store::SCDynamicStoreBuilder;

    let proxies = SCDynamicStoreBuilder::new("ibis").build()?.get_proxies()?;
    let value = |key: &'static str| {
        proxies
            .find(CFString::from_static_string(key))
            .map(|value| value.clone())
    };
    let number = |key| value(key)?.downcast::<CFNumber>()?.to_i64();
    if number("HTTPSEnable") != Some(1) {
        return None;
    }
    let host = value("HTTPSProxy")?.downcast::<CFString>()?.to_string();
    proxy(&host, number("HTTPSPort").unwrap_or(443))
}

/// Other systems name their proxy in the environment or settings the client reads.
#[cfg(not(target_os = "macos"))]
pub fn system_proxy() -> Option<SystemProxy> {
    None
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn proxy(host: &str, port: i64) -> Option<SystemProxy> {
    let host = host.trim();
    let port = u16::try_from(port).ok().filter(|port| *port != 0)?;
    (!host.is_empty() && !host.contains(['/', '@', ' '])).then(|| SystemProxy {
        host: host.to_owned(),
        port,
    })
}

#[cfg(test)]
mod tests {
    use super::{SystemProxy, proxy};

    #[test]
    fn only_a_plain_host_and_port_make_a_proxy() {
        assert_eq!(proxy(" ", 8080), None);
        assert_eq!(proxy("proxy.invalid", 0), None);
        assert_eq!(proxy("proxy.invalid", 70_000), None);
        assert_eq!(proxy("user@proxy.invalid", 3128), None);
        assert_eq!(
            proxy(" proxy.invalid ", 3128),
            Some(SystemProxy {
                host: "proxy.invalid".into(),
                port: 3128
            })
        );
    }
}
