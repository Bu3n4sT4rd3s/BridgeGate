//! `if_addrs::get_if_addrs` para la Vita: newlib no tiene `getifaddrs`, así que se averigua la IP
//! local por la que se sale a internet (socket UDP «conectado», sin enviar nada).
#[cfg(not(target_os = "vita"))]
pub use if_addrs::*;

#[cfg(target_os = "vita")]
use std::net::{IpAddr, UdpSocket};

#[cfg(target_os = "vita")]
pub struct Interface {
    ip: IpAddr,
}

#[cfg(target_os = "vita")]
impl Interface {
    pub fn ip(&self) -> IpAddr {
        self.ip
    }
}

#[cfg(target_os = "vita")]
pub fn get_if_addrs() -> std::io::Result<Vec<Interface>> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.connect("195.201.27.175:8443")?;
    Ok(vec![Interface { ip: s.local_addr()?.ip() }])
}
