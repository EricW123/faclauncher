//! 服务器地址校验。不依赖 UI。
//!
//! 接受的格式：`host`、`host:port`、`[IPv6]`、`[IPv6]:port`。
//! host 可以是 IPv4 或域名；端口必须是 1–65535 的整数。

use std::net::Ipv6Addr;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AddressError {
    #[error("地址不能为空")]
    Empty,
    #[error("主机名不能为空")]
    EmptyHost,
    #[error("主机名包含非法字符")]
    InvalidHost,
    #[error("IPv6 地址格式错误")]
    InvalidIpv6,
    #[error("IPv6 地址请用方括号括起来，例如 [::1]:34197")]
    UnbracketedIpv6,
    #[error("端口必须是 1–65535 之间的整数")]
    InvalidPort,
}

/// 校验地址。传入前应先去掉首尾空白（本函数也会忽略首尾空白）。
pub fn validate_address(input: &str) -> Result<(), AddressError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(AddressError::Empty);
    }

    if let Some(rest) = s.strip_prefix('[') {
        let (ip, after) = rest.split_once(']').ok_or(AddressError::InvalidIpv6)?;
        ip.parse::<Ipv6Addr>()
            .map_err(|_| AddressError::InvalidIpv6)?;
        return match after {
            "" => Ok(()),
            _ => match after.strip_prefix(':') {
                Some(port) => validate_port(port),
                None => Err(AddressError::InvalidIpv6),
            },
        };
    }

    let (host, port) = match s.matches(':').count() {
        0 => (s, None),
        1 => {
            let (h, p) = s.split_once(':').expect("contains one colon");
            (h, Some(p))
        }
        _ if s.parse::<Ipv6Addr>().is_ok() => return Err(AddressError::UnbracketedIpv6),
        _ => return Err(AddressError::InvalidHost),
    };

    validate_host(host)?;
    port.map_or(Ok(()), validate_port)
}

fn validate_host(host: &str) -> Result<(), AddressError> {
    if host.is_empty() {
        return Err(AddressError::EmptyHost);
    }
    let ok = host
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_'));
    if ok {
        Ok(())
    } else {
        Err(AddressError::InvalidHost)
    }
}

fn validate_port(port: &str) -> Result<(), AddressError> {
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(AddressError::InvalidPort);
    }
    match port.parse::<u32>() {
        Ok(1..=65535) => Ok(()),
        _ => Err(AddressError::InvalidPort),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid() {
        for a in [
            "1.2.3.4",
            "1.2.3.4:34197",
            "a.com",
            "a.com:34197",
            "my-server.example.org:1",
            "localhost:65535",
            "[::1]",
            "[::1]:34197",
            "[2001:db8::1]:34197",
            "  a.com:34197  ",
            "例子.中国:34197",
        ] {
            assert_eq!(validate_address(a), Ok(()), "{a}");
        }
    }

    #[test]
    fn rejects_invalid() {
        use AddressError::*;
        let cases = [
            ("", Empty),
            ("   ", Empty),
            ("a.com:0", InvalidPort),
            ("a.com:99999", InvalidPort),
            ("a.com:65536", InvalidPort),
            ("a.com:", InvalidPort),
            ("a.com:abc", InvalidPort),
            ("a.com:-1", InvalidPort),
            ("a.com:+80", InvalidPort),
            ("a.com:99999999999999999999", InvalidPort),
            (":34197", EmptyHost),
            ("a com", InvalidHost),
            ("a.com/x", InvalidHost),
            ("a:b:c", InvalidHost),
            ("::1", UnbracketedIpv6),
            ("[::1", InvalidIpv6),
            ("[nope]:1", InvalidIpv6),
            ("[::1]x", InvalidIpv6),
            ("[::1]:0", InvalidPort),
            ("[::1]:70000", InvalidPort),
        ];
        for (a, want) in cases {
            assert_eq!(validate_address(a), Err(want), "{a:?}");
        }
    }
}
