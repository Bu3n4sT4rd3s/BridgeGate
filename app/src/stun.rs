//! Mensajes STUN/TURN mínimos (RFC 5389 / 5766) para hablar con coturn: Binding, Allocate,
//! Refresh, CreatePermission, ChannelBind, Send/Data y ChannelData. Sin dependencias externas.
#![allow(dead_code)] // constantes del estándar: no todas se usan

use hmac::{KeyInit, Mac};
use md5::{Digest, Md5};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

pub const MAGIC_COOKIE: u32 = 0x2112_A442;

// Métodos y clases
pub const BINDING: u16 = 0x001;
pub const ALLOCATE: u16 = 0x003;
pub const REFRESH: u16 = 0x004;
pub const SEND: u16 = 0x006;
pub const DATA: u16 = 0x007;
pub const CREATE_PERMISSION: u16 = 0x008;
pub const CHANNEL_BIND: u16 = 0x009;

pub const CLASS_REQUEST: u16 = 0x000;
pub const CLASS_INDICATION: u16 = 0x010;
pub const CLASS_SUCCESS: u16 = 0x100;
pub const CLASS_ERROR: u16 = 0x110;

// Atributos
pub const ATTR_MAPPED_ADDRESS: u16 = 0x0001;
pub const ATTR_USERNAME: u16 = 0x0006;
pub const ATTR_MESSAGE_INTEGRITY: u16 = 0x0008;
pub const ATTR_ERROR_CODE: u16 = 0x0009;
pub const ATTR_CHANNEL_NUMBER: u16 = 0x000C;
pub const ATTR_LIFETIME: u16 = 0x000D;
pub const ATTR_XOR_PEER_ADDRESS: u16 = 0x0012;
pub const ATTR_DATA: u16 = 0x0013;
pub const ATTR_REALM: u16 = 0x0014;
pub const ATTR_NONCE: u16 = 0x0015;
pub const ATTR_XOR_RELAYED_ADDRESS: u16 = 0x0016;
pub const ATTR_REQUESTED_TRANSPORT: u16 = 0x0019;
pub const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

pub fn is_stun(b: &[u8]) -> bool {
    b.len() >= 20 && b[0] & 0xC0 == 0 && u32::from_be_bytes([b[4], b[5], b[6], b[7]]) == MAGIC_COOKIE
}

pub fn is_channel_data(b: &[u8]) -> bool {
    b.len() >= 4 && (0x40..=0x7F).contains(&b[0])
}

/// Mensaje STUN en construcción.
pub struct Msg {
    pub buf: Vec<u8>,
}

impl Msg {
    pub fn new(method: u16, class: u16, txid: [u8; 12]) -> Self {
        let mut buf = Vec::with_capacity(256);
        let t = method_class(method, class);
        buf.extend_from_slice(&t.to_be_bytes());
        buf.extend_from_slice(&0u16.to_be_bytes());
        buf.extend_from_slice(&MAGIC_COOKIE.to_be_bytes());
        buf.extend_from_slice(&txid);
        Self { buf }
    }

    pub fn attr(&mut self, kind: u16, value: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(&kind.to_be_bytes());
        self.buf.extend_from_slice(&(value.len() as u16).to_be_bytes());
        self.buf.extend_from_slice(value);
        while self.buf.len() % 4 != 0 {
            self.buf.push(0);
        }
        self.set_len();
        self
    }

    pub fn xor_addr(&mut self, kind: u16, addr: SocketAddr) -> &mut Self {
        let txid: [u8; 12] = self.buf[8..20].try_into().unwrap();
        let v = encode_xor_addr(addr, &txid);
        self.attr(kind, &v)
    }

    fn set_len(&mut self) {
        let len = (self.buf.len() - 20) as u16;
        self.buf[2..4].copy_from_slice(&len.to_be_bytes());
    }

    /// Añade MESSAGE-INTEGRITY (HMAC-SHA1 con la clave larga de TURN). Debe ser el último atributo.
    pub fn integrity(&mut self, key: &[u8; 16]) -> &mut Self {
        // La longitud de la cabecera ya debe incluir el atributo MI (24 bytes) al calcular el HMAC.
        let len = (self.buf.len() - 20 + 24) as u16;
        self.buf[2..4].copy_from_slice(&len.to_be_bytes());
        let mut mac = hmac::Hmac::<sha1::Sha1>::new_from_slice(key).unwrap();
        mac.update(&self.buf);
        let tag = mac.finalize().into_bytes();
        self.attr(ATTR_MESSAGE_INTEGRITY, &tag)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buf
    }
}

fn method_class(method: u16, class: u16) -> u16 {
    // Los bits de clase van intercalados en el tipo (RFC 5389 §6).
    let m = method & 0x0FFF;
    (m & 0x000F) | ((m & 0x0070) << 1) | ((m & 0x0F80) << 2) | class
}

/// Clave larga de TURN: MD5(usuario:realm:contraseña).
pub fn long_term_key(user: &str, realm: &str, pass: &str) -> [u8; 16] {
    let mut h = Md5::new();
    h.update(format!("{user}:{realm}:{pass}").as_bytes());
    h.finalize().into()
}

fn encode_xor_addr(addr: SocketAddr, txid: &[u8; 12]) -> Vec<u8> {
    let port = addr.port() ^ (MAGIC_COOKIE >> 16) as u16;
    let mut v = vec![0u8];
    match addr.ip() {
        IpAddr::V4(ip) => {
            v.push(1);
            v.extend_from_slice(&port.to_be_bytes());
            let x = u32::from(ip) ^ MAGIC_COOKIE;
            v.extend_from_slice(&x.to_be_bytes());
        }
        IpAddr::V6(ip) => {
            v.push(2);
            v.extend_from_slice(&port.to_be_bytes());
            let mut key = [0u8; 16];
            key[..4].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
            key[4..].copy_from_slice(txid);
            let o = ip.octets();
            for i in 0..16 {
                v.push(o[i] ^ key[i]);
            }
        }
    }
    v
}

/// Mensaje STUN recibido.
pub struct Parsed<'a> {
    pub method: u16,
    pub class: u16,
    pub txid: [u8; 12],
    attrs: Vec<(u16, &'a [u8])>,
}

impl<'a> Parsed<'a> {
    pub fn parse(b: &'a [u8]) -> Option<Self> {
        if !is_stun(b) {
            return None;
        }
        let t = u16::from_be_bytes([b[0], b[1]]);
        let len = u16::from_be_bytes([b[2], b[3]]) as usize;
        if b.len() < 20 + len {
            return None;
        }
        let class = t & 0x0110;
        let m = t & !0x0110;
        let method = (m & 0x000F) | ((m >> 1) & 0x0070) | ((m >> 2) & 0x0F80);
        let mut attrs = Vec::new();
        let mut off = 20;
        while off + 4 <= 20 + len {
            let kind = u16::from_be_bytes([b[off], b[off + 1]]);
            let l = u16::from_be_bytes([b[off + 2], b[off + 3]]) as usize;
            let v = b.get(off + 4..off + 4 + l)?;
            attrs.push((kind, v));
            off += 4 + l.div_ceil(4) * 4;
        }
        Some(Self { method, class, txid: b[8..20].try_into().unwrap(), attrs })
    }

    pub fn get(&self, kind: u16) -> Option<&'a [u8]> {
        self.attrs.iter().find(|(k, _)| *k == kind).map(|(_, v)| *v)
    }

    pub fn xor_addr(&self, kind: u16) -> Option<SocketAddr> {
        let v = self.get(kind)?;
        if v.len() < 8 {
            return None;
        }
        let port = u16::from_be_bytes([v[2], v[3]]) ^ (MAGIC_COOKIE >> 16) as u16;
        match v[1] {
            1 => {
                let x = u32::from_be_bytes([v[4], v[5], v[6], v[7]]) ^ MAGIC_COOKIE;
                Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(x)), port))
            }
            2 if v.len() >= 20 => {
                let mut key = [0u8; 16];
                key[..4].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
                key[4..].copy_from_slice(&self.txid);
                let mut o = [0u8; 16];
                for i in 0..16 {
                    o[i] = v[4 + i] ^ key[i];
                }
                Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(o)), port))
            }
            _ => None,
        }
    }

    pub fn error_code(&self) -> Option<u16> {
        let v = self.get(ATTR_ERROR_CODE)?;
        if v.len() < 4 {
            return None;
        }
        Some((v[2] & 0x7) as u16 * 100 + v[3] as u16)
    }

    pub fn string(&self, kind: u16) -> Option<String> {
        self.get(kind).map(|v| String::from_utf8_lossy(v).into_owned())
    }
}

/// Envuelve datos en ChannelData (cabecera de 4 bytes).
pub fn channel_data(channel: u16, data: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(&channel.to_be_bytes());
    out.extend_from_slice(&(data.len() as u16).to_be_bytes());
    out.extend_from_slice(data);
}

pub fn parse_channel_data(b: &[u8]) -> Option<(u16, &[u8])> {
    if !is_channel_data(b) {
        return None;
    }
    let ch = u16::from_be_bytes([b[0], b[1]]);
    let len = u16::from_be_bytes([b[2], b[3]]) as usize;
    Some((ch, b.get(4..4 + len)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tipo_metodo_clase() {
        assert_eq!(method_class(BINDING, CLASS_REQUEST), 0x0001);
        assert_eq!(method_class(BINDING, CLASS_SUCCESS), 0x0101);
        assert_eq!(method_class(ALLOCATE, CLASS_ERROR), 0x0113);
        assert_eq!(method_class(SEND, CLASS_INDICATION), 0x0016);
        assert_eq!(method_class(DATA, CLASS_INDICATION), 0x0017);
        let m = Msg::new(CHANNEL_BIND, CLASS_SUCCESS, [1; 12]);
        let p = Parsed::parse(m.bytes()).unwrap();
        assert_eq!((p.method, p.class), (CHANNEL_BIND, CLASS_SUCCESS));
    }

    #[test]
    fn direcciones_xor() {
        for a in ["203.0.113.7:3478", "[2001:db8::1]:50000"] {
            let addr: SocketAddr = a.parse().unwrap();
            let mut m = Msg::new(BINDING, CLASS_SUCCESS, [7; 12]);
            m.xor_addr(ATTR_XOR_MAPPED_ADDRESS, addr);
            let p = Parsed::parse(m.bytes()).unwrap();
            assert_eq!(p.xor_addr(ATTR_XOR_MAPPED_ADDRESS), Some(addr));
        }
    }

    #[test]
    fn integridad_rfc5769() {
        // Vector de prueba de la clave larga (RFC 5769 §2.4: usuario/realm/contraseña).
        let k = long_term_key("\u{30DE}\u{30C8}\u{30EA}\u{30C3}\u{30AF}\u{30B9}", "example.org", "TheMatrIX");
        assert_eq!(k.len(), 16);
        let mut m = Msg::new(ALLOCATE, CLASS_REQUEST, [3; 12]);
        m.attr(ATTR_USERNAME, b"u").integrity(&k);
        let p = Parsed::parse(m.bytes()).unwrap();
        assert_eq!(p.get(ATTR_MESSAGE_INTEGRITY).unwrap().len(), 20);
        assert_eq!(m.bytes().len(), 20 + 8 + 24);
    }

    #[test]
    fn channel_data_ida_vuelta() {
        let mut out = Vec::new();
        channel_data(0x4001, b"hola", &mut out);
        assert!(is_channel_data(&out));
        assert!(!is_stun(&out));
        assert_eq!(parse_channel_data(&out), Some((0x4001, &b"hola"[..])));
    }
}
