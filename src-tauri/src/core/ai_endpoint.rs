//! 模型接口地址校验（SSRF 防护）。
//!
//! AI 请求（`ai_chat` / 报告生成）与模型列表拉取都只在用户配置的 Base URL 上发起；
//! 这里统一做主机校验：只允许 http/https，拒绝 localhost、环回、私有与保留地址，
//! 避免被注入的页面代码把请求引向本机或内网服务。DNS 解析结果在连接层再次校验
//! （[`SafeResolver`]），重定向目标也必须通过同一套主机/同源/HTTPS 规则。

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};

fn blocked() -> String {
    "该地址指向本机或内网（SSRF 防护），请填写公网 http/https 接口地址".to_string()
}

pub(crate) fn blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..=127).contains(&o[1]))
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
                || o[0] >= 240
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return blocked_ip(IpAddr::V4(v4));
            }
            let seg = v6.segments();
            // IPv4 兼容地址（::a.b.c.d）与 NAT64（64:ff9b::/96）把 IPv4 藏在末 32 位，
            // 不解出来就会绕过整套 IPv4 规则。
            let v4_compatible = seg[..6].iter().all(|s| *s == 0);
            let nat64 =
                seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2..6].iter().all(|s| *s == 0);
            let siit = seg[..4].iter().all(|s| *s == 0) && seg[4] == 0xffff && seg[5] == 0;
            if v4_compatible || nat64 || siit {
                let embedded = std::net::Ipv4Addr::new(
                    (seg[6] >> 8) as u8,
                    (seg[6] & 0xff) as u8,
                    (seg[7] >> 8) as u8,
                    (seg[7] & 0xff) as u8,
                );
                return blocked_ip(IpAddr::V4(embedded));
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 0x0001) // 64:ff9b:1::/48 本地 NAT64
                || seg[0] == 0x2002 // 2002::/16 6to4
                || (seg[0] == 0x2001 && seg[1] == 0x0000) // 2001::/32 Teredo
                || (seg[0] == 0x0100 && seg[1..4].iter().all(|s| *s == 0)) // 100::/64 丢弃段
                || (seg[0] & 0xfe00) == 0xfc00 // fc00::/7 唯一本地
                || (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 链路本地
                || (seg[0] & 0xffc0) == 0xfec0 // fec0::/10 废弃站点本地
                || (seg[0] == 0x2001 && seg[1] == 0x0db8) // 2001:db8::/32 文档
                || (seg[0] & 0xff00) == 0xff00
        }
    }
}

fn is_obfuscated_ip_host(host: &str) -> bool {
    if host.contains('%') {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    if !(1..=4).contains(&parts.len()) {
        return false;
    }
    parts.iter().all(|p| {
        if p.is_empty() {
            return false;
        }
        if let Some(hex) = p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
            !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())
        } else {
            p.bytes().all(|b| b.is_ascii_digit())
        }
    })
}

/// 校验并规范化 Base URL：去掉首尾空白与末尾 `/`。
/// 非法/不安全地址返回中文错误（不含任何凭据）。
pub fn validate_base_url(raw: &str) -> Result<String, String> {
    if raw.chars().any(|c| c.is_control()) {
        return Err("Base URL 不得包含控制字符".to_string());
    }
    let base = raw.trim().trim_end_matches('/').to_string();
    if base.is_empty() {
        return Err("尚未配置 Base URL".to_string());
    }
    let lower = base.to_ascii_lowercase();
    let rest = if lower.starts_with("http://") {
        &base[7..]
    } else if lower.starts_with("https://") {
        &base[8..]
    } else {
        return Err("Base URL 必须以 http:// 或 https:// 开头".to_string());
    };
    if rest.contains(['?', '#', '\\']) {
        return Err("Base URL 不得包含查询参数、片段或反斜杠".to_string());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err("Base URL 不得包含用户名或密码".to_string());
    }
    let Some((_scheme, host, _port)) = url_parts(&base) else {
        return Err("Base URL 的主机或端口格式不正确".to_string());
    };
    if host.is_empty() {
        return Err("Base URL 缺少主机名".to_string());
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return Err(blocked());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if blocked_ip(ip) {
            return Err(blocked());
        }
    } else if is_obfuscated_ip_host(&host) {
        return Err(blocked());
    }
    Ok(base)
}

/// 数据抓取等内部出站请求的通用校验：只允许 http/https，拒绝本机/环回/私有/保留 host。
/// 与 [`validate_base_url`] 不同，这里允许查询参数与片段（行情 URL 均为固定公网主机）。
pub fn validate_outbound_url(raw: &str) -> Result<(), String> {
    if raw.chars().any(|c| c.is_control()) {
        return Err("请求地址不得包含控制字符".to_string());
    }
    let Some((_scheme, host, _port)) = url_parts(raw) else {
        return Err("请求地址必须为合法的公网 http/https URL".to_string());
    };
    if host.is_empty() {
        return Err("请求地址缺少主机名".to_string());
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return Err(blocked());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if blocked_ip(ip) {
            return Err(blocked());
        }
    } else if is_obfuscated_ip_host(&host) {
        return Err(blocked());
    }
    Ok(())
}

/// 携带 API Key 时必须使用 HTTPS；无 Key 时允许公网 HTTP。
pub fn validate_ai_target(raw: &str, has_key: bool) -> Result<String, String> {
    let base = validate_base_url(raw)?;
    if has_key && !base.to_ascii_lowercase().starts_with("https://") {
        return Err("携带 API Key 时必须使用 HTTPS 接口".to_string());
    }
    Ok(base)
}

/// 连接层 DNS 解析校验：解析结果里的任一地址命中本机/内网/保留段即拒绝。
/// ureq 使用本 resolver 的返回值连接，避免“先校验域名、再重新解析”的绕过。
pub struct SafeResolver;

impl ureq::Resolver for SafeResolver {
    fn resolve(&self, netloc: &str) -> std::io::Result<Vec<SocketAddr>> {
        let addrs: Vec<SocketAddr> = netloc
            .to_socket_addrs()
            .map_err(std::io::Error::other)?
            .collect();
        if addrs.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "域名没有可用地址",
            ));
        }
        if addrs.iter().any(|addr| blocked_ip(addr.ip())) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                blocked(),
            ));
        }
        Ok(addrs)
    }
}

/// 198.18.0.0/15：RFC 2544 基准测试段，Clash/Surge 等代理的 fake-ip DNS 模式会把公网域名解析到这里。
fn is_fake_ip_range(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 198 && (o[1] == 18 || o[1] == 19)
        }
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .is_some_and(|v4| is_fake_ip_range(IpAddr::V4(v4))),
    }
}

/// 行情/财报抓取的连接层校验：与 [`SafeResolver`] 相同地拒绝本机/内网/保留段，
/// 但放行 fake-ip 段（198.18.0.0/15），否则开启代理 TUN/fake-ip 模式的用户会丢失全部行情。
/// 抓取主机均为代码内固定的公网域名，fake-ip 地址只会由本机代理接管转发。
pub struct DataResolver;

impl ureq::Resolver for DataResolver {
    fn resolve(&self, netloc: &str) -> std::io::Result<Vec<SocketAddr>> {
        let addrs: Vec<SocketAddr> = netloc
            .to_socket_addrs()
            .map_err(std::io::Error::other)?
            .collect();
        if addrs.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "域名没有可用地址",
            ));
        }
        if addrs
            .iter()
            .any(|addr| blocked_ip(addr.ip()) && !is_fake_ip_range(addr.ip()))
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                blocked(),
            ));
        }
        Ok(addrs)
    }
}

/// 统一关闭自动重定向；调用方只跟随通过 [`redirect_target`] 校验的目标。
pub fn safe_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(0)
        .resolver(SafeResolver)
        .build()
}

pub(crate) fn url_parts(raw: &str) -> Option<(&'static str, String, u16)> {
    let lower = raw.to_ascii_lowercase();
    let (scheme, rest) = if lower.starts_with("https://") {
        ("https", &raw[8..])
    } else if lower.starts_with("http://") {
        ("http", &raw[7..])
    } else {
        return None;
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') || authority.contains('\\') {
        return None;
    }
    let (host, port) = if let Some(after) = authority.strip_prefix('[') {
        let end = after.find(']')?;
        let host = &after[..end];
        if host.contains('%') {
            return None;
        }
        let trailing = &after[end + 1..];
        let port = if trailing.is_empty() {
            None
        } else {
            let p = trailing.strip_prefix(':')?;
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(p.parse::<u16>().ok()?)
        };
        (host.to_string(), port)
    } else if let Some((host, port)) = authority.split_once(':') {
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        (host.to_string(), Some(port.parse::<u16>().ok()?))
    } else {
        (authority.to_string(), None)
    };
    let default_port = if scheme == "https" { 443 } else { 80 };
    Some((
        scheme,
        host.trim_end_matches('.').to_ascii_lowercase(),
        port.unwrap_or(default_port),
    ))
}

pub fn same_origin(a: &str, b: &str) -> bool {
    match (url_parts(a), url_parts(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn reject_userinfo(location: &str) -> Result<(), String> {
    let lower = location.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &location[8..]
    } else if lower.starts_with("http://") {
        &location[7..]
    } else {
        location
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err("重定向地址不得包含用户名/密码".to_string());
    }
    Ok(())
}

fn build_redirect_url(current: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if loc.is_empty() || loc.chars().any(|c| c.is_control()) {
        return Err("重定向地址为空或包含控制字符".to_string());
    }
    if loc.contains('\\') || loc.contains('\0') {
        return Err("重定向地址包含非法字符".to_string());
    }
    let lower = loc.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        reject_userinfo(loc)?;
        return Ok(loc.to_string());
    }
    let Some((scheme, _, _)) = url_parts(current) else {
        return Err("当前地址不是有效的 http/https 地址".to_string());
    };
    if let Some(rest) = loc.strip_prefix("//") {
        reject_userinfo(&format!("{scheme}://{rest}"))?;
        return Ok(format!("{scheme}://{rest}"));
    }
    if loc.starts_with('/') {
        if loc.split('/').any(|seg| seg == "..") {
            return Err("重定向路径不得包含 ..".to_string());
        }
        let rest = current
            .split_once("://")
            .map(|(_, r)| r)
            .unwrap_or(current);
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        return Ok(format!("{scheme}://{authority}{loc}"));
    }
    Err("重定向地址必须是绝对 URL 或同源绝对路径".to_string())
}

/// 校验并返回重定向目标：必须公网、带 Key 时必须 HTTPS、且必须与当前地址同源。
pub fn redirect_target(current: &str, location: &str, has_key: bool) -> Result<String, String> {
    let target = build_redirect_url(current, location)?;
    let target = validate_ai_target(&target, has_key)?;
    if !same_origin(current, &target) {
        return Err("拒绝跨域重定向，避免向其他主机发送请求内容".to_string());
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(url: &str) {
        assert!(validate_base_url(url).is_ok(), "应接受：{url}");
    }

    fn denied(url: &str) {
        assert!(validate_base_url(url).is_err(), "应拒绝：{url}");
    }

    #[test]
    fn accepts_public_http_and_https() {
        ok("https://opencode.ai/zen/go/v1");
        ok("https://api.example.com:8443/v1/");
        ok("http://example.com");
    }

    #[test]
    fn rejects_userinfo_query_fragment_and_control_chars() {
        denied("https://user:pass@example.com/v1");
        denied("https://user@example.com/v1");
        denied("https://@example.com/v1");
        denied("https://example.com/v1?key=secret");
        denied("https://example.com/v1#frag");
        denied("https://example.com\\v1");
        denied("https://example.com/v1\n");
        denied("https://example.com/v1\r\nX-Test: 1");
        denied("https://example.com/v1\t");
        denied("https://example.com/v1\0");
    }

    #[test]
    fn rejects_non_http_schemes() {
        denied("ftp://example.com/v1");
        denied("file:///etc/passwd");
        denied("example.com/v1");
        denied("  ");
    }

    #[test]
    fn rejects_loopback_and_localhost_names() {
        denied("http://localhost:1234/v1");
        denied("http://LOCALHOST/v1");
        denied("http://api.localhost/v1");
        denied("http://127.0.0.1:11434/v1");
        denied("http://127.9.9.9/v1");
        denied("http://[::1]:8080/v1");
        denied("http://user:pass@127.0.0.1/v1");
    }

    #[test]
    fn rejects_private_and_reserved_ipv4() {
        denied("http://10.0.0.5/v1");
        denied("http://172.16.3.9/v1");
        denied("http://192.168.1.2/v1");
        denied("http://169.254.1.1/v1");
        denied("http://100.64.0.1/v1");
        denied("http://198.18.0.1/v1");
        denied("http://0.0.0.0/v1");
        denied("http://192.0.2.10/v1");
        denied("http://203.0.113.7/v1");
        denied("http://224.0.0.1/v1");
        denied("http://240.0.0.1/v1");
    }

    #[test]
    fn rejects_reserved_ipv6() {
        denied("http://[fe80::1]/v1");
        denied("http://[fd00::1]/v1");
        denied("http://[2001:db8::1]/v1");
        denied("http://[::ffff:127.0.0.1]/v1");
        denied("http://[::ffff:10.0.0.7]/v1");
    }

    #[test]
    fn rejects_v4_compatible_and_nat64_embedded_addresses() {
        // IPv4 兼容地址 ::a.b.c.d
        denied("http://[::7f00:1]/v1");
        denied("http://[::a00:1]/v1");
        // NAT64 64:ff9b::/96
        denied("http://[64:ff9b::7f00:1]/v1");
        denied("http://[64:ff9b::0a00:0001]/v1");
        // 公网地址不得被误杀
        ok("http://[64:ff9b::808:808]/v1");
    }

    #[test]
    fn rejects_numeric_host_variants() {
        denied("http://2130706433/v1");
        denied("http://0177.0.0.1/v1");
    }

    #[test]
    fn outbound_url_validation_handles_query_strings_and_private_hosts() {
        // 行情/财报接口带查询参数，必须放行公网主机。
        assert!(validate_outbound_url(
            "https://datacenter-web.eastmoney.com/api/data/v1/get?reportName=RPT_DMSK_FN_INCOME&pageSize=5"
        )
        .is_ok());
        assert!(validate_outbound_url("http://push2his.eastmoney.com/api/qt/stock/kline/get?lmt=1250").is_ok());
        for bad in [
            "http://localhost:8080/api",
            "http://api.localhost/api",
            "http://127.0.0.1:8000/api",
            "http://10.0.0.5/api",
            "http://172.16.3.9/api",
            "http://192.168.1.2/api",
            "http://169.254.1.1/api",
            "http://100.64.0.1/api",
            "http://198.18.0.1/api",
            "http://0.0.0.0/api",
            "http://[::1]:9000/api",
            "http://[fe80::1]/api",
            "http://[fd00::1]/api",
            "http://2130706433/api",
            "ftp://example.com/api",
            "file:///etc/passwd",
            "example.com/api",
            "https://example.com/api\nX-Test: 1",
        ] {
            assert!(validate_outbound_url(bad).is_err(), "应拒绝：{bad}");
        }
    }

    #[test]
    fn normalizes_trailing_slash() {
        assert_eq!(
            validate_base_url("https://example.com/v1///").unwrap(),
            "https://example.com/v1"
        );
    }

    #[test]
    fn carrying_a_key_requires_https() {
        assert!(validate_ai_target("http://example.com/v1", true).is_err());
        assert!(validate_ai_target("https://example.com/v1", true).is_ok());
        assert!(validate_ai_target("http://example.com/v1", false).is_ok());
    }

    #[test]
    fn safe_resolver_rejects_resolved_loopback_private_and_reserved() {
        use ureq::Resolver as _;
        assert!(SafeResolver.resolve("localhost:80").is_err());
        assert!(SafeResolver.resolve("127.0.0.1:80").is_err());
        assert!(SafeResolver.resolve("10.0.0.1:80").is_err());
        assert!(SafeResolver.resolve("169.254.1.1:80").is_err());
        assert!(SafeResolver.resolve("1.1.1.1:443").is_ok());
        // SafeResolver（AI 用户自填地址）仍拒绝 fake-ip 段；DataResolver（固定行情主机）放行。
        assert!(SafeResolver.resolve("198.18.0.7:443").is_err());
        assert!(DataResolver.resolve("198.18.0.7:443").is_ok());
        assert!(DataResolver.resolve("198.19.255.1:443").is_ok());
        assert!(DataResolver.resolve("1.1.1.1:443").is_ok());
        for bad in ["localhost:80", "127.0.0.1:80", "10.0.0.1:80", "192.168.1.1:80", "169.254.1.1:80", "100.64.0.1:80"] {
            assert!(DataResolver.resolve(bad).is_err(), "DataResolver 应拒绝：{bad}");
        }
    }

    #[test]
    fn redirect_target_checks_scheme_origin_and_private_hosts() {
        let current = "https://api.example.com/v1/chat";
        assert_eq!(
            redirect_target(current, "/v1/next", true).unwrap(),
            "https://api.example.com/v1/next"
        );
        assert!(redirect_target(current, "https://api.example.com/v2", true).is_ok());
        assert!(redirect_target(current, "http://api.example.com/v2", true).is_err());
        assert!(redirect_target(current, "https://other.example.com/v2", true).is_err());
        assert!(redirect_target(current, "https://127.0.0.1/v2", false).is_err());
        assert!(redirect_target(current, "//127.0.0.1/v2", false).is_err());
        assert!(redirect_target(current, "next", false).is_err());
        assert!(redirect_target(current, "https://user:pass@api.example.com/v2", true).is_err());
    }

    #[test]
    fn same_origin_uses_scheme_host_and_effective_port() {
        assert!(same_origin(
            "https://Example.com/v1",
            "https://example.com:443/v2"
        ));
        assert!(!same_origin("https://example.com", "http://example.com"));
        assert!(!same_origin(
            "https://example.com",
            "https://example.com:8443"
        ));
    }

    #[test]
    fn blocks_extended_ipv6_transition_ranges_obfuscated_hosts_and_bad_authority() {
        use std::str::FromStr;
        for ip in [
            "64:ff9b:1::7f00:1",
            "2002:7f00:1::",
            "2001::1",
            "fec0::1",
            "100::1",
            "::ffff:0:7f00:1",
        ] {
            let parsed = IpAddr::from_str(ip).expect(ip);
            assert!(blocked_ip(parsed), "must block IPv6 {ip}");
        }
        for bad in [
            "http://0x7f000001/v1",
            "http://0x7f.0.0.1/v1",
            "http://[::1%eth0]/v1",
            "https://user@api.example.com/v1",
            r"https://api.example.com\evil/v1",
            "https://api.example.com:99999/v1",
        ] {
            assert!(validate_base_url(bad).is_err(), "validate_base_url must reject {bad}");
            assert!(validate_outbound_url(bad).is_err(), "validate_outbound_url must reject {bad}");
        }
    }
}
