//! UPnP IGD mínimo: abrir en el router un puerto UDP hacia este PC (para el paquete mágico del
//! encendido a distancia), sin que el usuario tenga que entrar en el router. Funciona con
//! cualquier operador cuyo router tenga UPnP activado (la mayoría lo trae de serie).

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

/// Un router con UPnP.
#[derive(Debug, Clone, PartialEq)]
pub struct Igd {
    pub control_url: String,
    pub service: String,
    /// IP de este PC en la red del router.
    pub local_ip: Ipv4Addr,
    pub name: String,
}

/// Busca el router (SSDP) y su servicio de puertos. `None` si no hay o no tiene UPnP.
pub fn discover() -> Option<Igd> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(700))).ok()?;
    for st in ["urn:schemas-upnp-org:device:InternetGatewayDevice:1", "urn:schemas-upnp-org:device:InternetGatewayDevice:2", "urn:schemas-upnp-org:service:WANIPConnection:1", "urn:schemas-upnp-org:service:WANPPPConnection:1"] {
        let msg = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n");
        let _ = sock.send_to(msg.as_bytes(), "239.255.255.250:1900");
    }
    let mut buf = [0u8; 2048];
    let t = std::time::Instant::now();
    let mut seen: Vec<String> = Vec::new();
    while t.elapsed() < Duration::from_secs(3) {
        let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
        let text = String::from_utf8_lossy(&buf[..n]);
        let Some(loc) = header(&text, "location") else { continue };
        if seen.contains(&loc) {
            continue;
        }
        seen.push(loc.clone());
        let Ok(desc) = http_get(&loc) else { continue };
        let Some((service, ctrl)) = find_service(&desc) else { continue };
        let control_url = join_url(&loc, &ctrl);
        let local_ip = local_ip_towards(from)?;
        let name = tag(&desc, "friendlyName").unwrap_or_default();
        return Some(Igd { control_url, service, local_ip, name });
    }
    None
}

/// Abre `external` (UDP) hacia `internal_ip:internal_port`, para siempre (lease 0).
pub fn add_udp(igd: &Igd, external: u16, internal_ip: &str, internal_port: u16, desc: &str) -> Result<(), String> {
    let body = format!(
        "<NewRemoteHost></NewRemoteHost><NewExternalPort>{external}</NewExternalPort><NewProtocol>UDP</NewProtocol><NewInternalPort>{internal_port}</NewInternalPort><NewInternalClient>{internal_ip}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>{desc}</NewPortMappingDescription><NewLeaseDuration>0</NewLeaseDuration>"
    );
    soap(igd, "AddPortMapping", &body).map(|_| ())
}

/// IP pública según el router (puede ser de CG-NAT: 100.64.x.x o privada → no llegará nada desde fuera).
pub fn external_ip(igd: &Igd) -> Option<String> {
    soap(igd, "GetExternalIPAddress", "").ok().and_then(|r| tag(&r, "NewExternalIPAddress"))
}

/// ¿Es una IP detrás de otro NAT del operador (CG-NAT) o privada?
pub fn is_cgnat_or_private(ip: &str) -> bool {
    match ip.parse::<Ipv4Addr>() {
        Ok(a) => a.is_private() || a.is_loopback() || a.is_unspecified() || (a.octets()[0] == 100 && (64..128).contains(&a.octets()[1])),
        Err(_) => true,
    }
}

fn soap(igd: &Igd, action: &str, args: &str) -> Result<String, String> {
    let env = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{}\">{args}</u:{action}></s:Body></s:Envelope>",
        igd.service
    );
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(5))).http_status_as_error(false).build().into();
    let r = agent
        .post(&igd.control_url)
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPAction", &format!("\"{}#{action}\"", igd.service))
        .send(env.as_bytes())
        .map_err(|e| format!("{e}"))?;
    let ok = r.status().is_success();
    let text = r.into_body().read_to_string().map_err(|e| format!("{e}"))?;
    if ok {
        Ok(text)
    } else {
        Err(format!("el router dice: {} {}", tag(&text, "errorCode").unwrap_or_default(), tag(&text, "errorDescription").unwrap_or_default()).trim().to_string())
    }
}

fn http_get(url: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(4))).build().into();
    let r = agent.get(url).call().map_err(|e| format!("{e}"))?;
    r.into_body().with_config().limit(256 * 1024).read_to_string().map_err(|e| format!("{e}"))
}

fn local_ip_towards(router: SocketAddr) -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(router).ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v) => Some(v),
        _ => None,
    }
}

fn header(resp: &str, name: &str) -> Option<String> {
    resp.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
    })
}

/// Contenido del primer `<tag>…</tag>` (sin prefijo de espacio de nombres).
fn tag(xml: &str, name: &str) -> Option<String> {
    let lower = xml;
    let mut i = 0;
    while let Some(p) = lower[i..].find('<') {
        let start = i + p + 1;
        let end = lower[start..].find('>')? + start;
        let t = &lower[start..end];
        let bare = t.rsplit(':').next().unwrap_or(t);
        if bare == name {
            let close = lower[end + 1..].find("</")? + end + 1;
            return Some(lower[end + 1..close].trim().to_string());
        }
        i = end + 1;
    }
    None
}

/// El servicio WANIPConnection (o WANPPPConnection) y su controlURL.
fn find_service(desc: &str) -> Option<(String, String)> {
    for block in desc.split("<service>").skip(1) {
        let block = block.split("</service>").next().unwrap_or(block);
        let st = tag(block, "serviceType")?;
        if st.contains("WANIPConnection") || st.contains("WANPPPConnection") {
            return Some((st, tag(block, "controlURL")?));
        }
    }
    None
}

fn join_url(base: &str, path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        return path.to_string();
    }
    let scheme_end = base.find("://").map(|i| i + 3).unwrap_or(0);
    let host_end = base[scheme_end..].find('/').map(|i| i + scheme_end).unwrap_or(base.len());
    format!("{}/{}", &base[..host_end], path.trim_start_matches('/'))
}

/// Puerto externo para este PC (fijo por PC: así no choca con otro PC de la misma casa).
pub fn port_for(host_id: &str) -> u16 {
    let h = host_id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    40000 + (h % 2000) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_upnp() {
        let desc = r#"<root><device><friendlyName>Router HGU</friendlyName><serviceList>
            <service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3f</controlURL></service>
            <service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/upnp/control/WANIPConn1</controlURL></service>
            </serviceList></device></root>"#;
        assert_eq!(find_service(desc), Some(("urn:schemas-upnp-org:service:WANIPConnection:1".into(), "/upnp/control/WANIPConn1".into())));
        assert_eq!(tag(desc, "friendlyName").as_deref(), Some("Router HGU"));
        assert_eq!(join_url("http://192.168.1.1:5000/rootDesc.xml", "/upnp/control/WANIPConn1"), "http://192.168.1.1:5000/upnp/control/WANIPConn1");
        assert_eq!(join_url("http://192.168.1.1:5000/a/b.xml", "ctl"), "http://192.168.1.1:5000/ctl");
        let resp = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=120\r\nLocation: http://192.168.1.1:5000/rootDesc.xml\r\n\r\n";
        assert_eq!(header(resp, "location").as_deref(), Some("http://192.168.1.1:5000/rootDesc.xml"));
        let soap = r#"<s:Envelope><s:Body><u:GetExternalIPAddressResponse><NewExternalIPAddress>83.40.174.9</NewExternalIPAddress></u:GetExternalIPAddressResponse></s:Body></s:Envelope>"#;
        assert_eq!(tag(soap, "NewExternalIPAddress").as_deref(), Some("83.40.174.9"));
        assert!(is_cgnat_or_private("100.72.1.1") && is_cgnat_or_private("192.168.1.1") && !is_cgnat_or_private("83.40.174.9"));
        let p = port_for("AB12-CD34-EF56-GH78");
        assert!((40000..42000).contains(&p) && p == port_for("AB12-CD34-EF56-GH78"));
    }
}
