use std::net::Ipv4Addr;

pub fn parse_admin_multicast(value: &str) -> Result<Ipv4Addr, String> {
    let addr: Ipv4Addr = value
        .parse()
        .map_err(|_| format!("'{value}' is not a valid IPv4 address"))?;

    if !addr.is_multicast() {
        return Err(format!("{addr} is not an IPv4 multicast address"));
    }

    if addr.octets()[0] != 239 {
        return Err(format!(
            "{addr} is multicast, but not in the administratively scoped 239.0.0.0/8 range"
        ));
    }

    Ok(addr)
}

pub fn validate_port(port: u16) -> Result<(), String> {
    if port == 0 {
        Err("port must be greater than 0".to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_admin_multicast_boundaries_and_rejects_invalid() {
        for (input, expected) in [
            ("239.0.0.0", Ipv4Addr::new(239, 0, 0, 0)),
            ("239.10.10.1", Ipv4Addr::new(239, 10, 10, 1)),
            ("239.255.255.255", Ipv4Addr::new(239, 255, 255, 255)),
        ] {
            assert_eq!(parse_admin_multicast(input).unwrap(), expected);
        }

        for invalid in [
            "",
            "not-an-ip",
            "192.168.1.10",
            "224.0.0.1",
            "238.255.255.255",
            "240.0.0.0",
        ] {
            assert!(parse_admin_multicast(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn validates_port_range() {
        assert!(validate_port(0).is_err());
        for valid in [1, 5004, u16::MAX] {
            assert!(validate_port(valid).is_ok(), "{valid}");
        }
    }
}
