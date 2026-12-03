use local_ip_address::list_afinet_netifas;
use std::fs;
use std::net::IpAddr;
use std::path::Path;

pub fn detect_hamachi_ip() -> Option<String> {
    let ifaces = list_afinet_netifas().ok()?;

    // 1st priority: IPv4 starting with "25." (Hamachi virtual subnet)
    for (_name, ip) in &ifaces {
        if let IpAddr::V4(v4) = ip {
            if v4.octets()[0] == 25 {
                return Some(v4.to_string());
            }
        }
    }

    // 2nd priority: interface explicitly named "hamachi"
    for (name, ip) in &ifaces {
        if let IpAddr::V4(v4) = ip {
            if name.to_lowercase().contains("hamachi") && !v4.is_loopback() {
                return Some(v4.to_string());
            }
        }
    }

    None
}

pub fn read_server_port(server_dir: &Path) -> u16 {
    let props_path = server_dir.join("server.properties");
    let Ok(content) = fs::read_to_string(props_path) else {
        return 25565;
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("server-port=") {
            if let Ok(port) = rest.trim().parse::<u16>() {
                return port;
            }
        }
    }

    25565
}
