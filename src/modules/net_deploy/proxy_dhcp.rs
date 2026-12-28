//! Lightweight Pure-Rust PXE 2.1 / RFC 4578 ProxyDHCP Responder (UDP 4011).
//! Replies ONLY to `PXEClient` requests with `yiaddr = 0.0.0.0` (never leases IP addresses,
//! so it coexists safely with any existing LAN router DHCP server without Option 66/67 setup).

use std::net::{Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const DHCP_MAGIC: [u8; 4] = [99, 130, 83, 99];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PxeDhcpClient {
    pub xid: [u8; 4],
    pub flags: [u8; 2],
    pub chaddr: [u8; 16],
    pub hlen: u8,
    pub msg_type: u8, // 1 = DISCOVER, 3 = REQUEST
    pub arch: u16,    // RFC 4578: 0 = BIOS, 7/9 = UEFI x64, 11 = UEFI ARM64
}

/// Selects the standard PXE bootfile based on RFC 4578 Option 93 client architecture.
pub fn select_pxe_bootfile(arch: u16) -> &'static str {
    match arch {
        7 | 9 => "EFI/BOOT/BOOTX64.EFI",
        11 => "EFI/BOOT/BOOTAA64.EFI",
        6 => "EFI/BOOT/BOOTIA32.EFI",
        _ => "pxelinux.0",
    }
}

/// Parses an incoming BOOTP/DHCP packet and returns `Some` iff it is a valid `PXEClient`
/// DHCPDISCOVER (1) or DHCPREQUEST (3).
pub fn parse_pxe_dhcp_request(pkt: &[u8]) -> Option<PxeDhcpClient> {
    if pkt.len() < 244 || pkt[0] != 1 || pkt[236..240] != DHCP_MAGIC {
        return None;
    }
    let hlen = pkt[2].min(16);
    let mut xid = [0u8; 4];
    xid.copy_from_slice(&pkt[4..8]);
    let mut flags = [0u8; 2];
    flags.copy_from_slice(&pkt[10..12]);
    let mut chaddr = [0u8; 16];
    chaddr.copy_from_slice(&pkt[28..44]);

    let mut msg_type = 0u8;
    let mut is_pxe = false;
    let mut arch = 0u16;
    let mut i = 240usize;
    while i < pkt.len() {
        let opt = pkt[i];
        if opt == 255 {
            break;
        }
        if opt == 0 {
            i += 1;
            continue;
        }
        if i + 1 >= pkt.len() {
            break;
        }
        let len = pkt[i + 1] as usize;
        if i + 2 + len > pkt.len() {
            break;
        }
        let data = &pkt[i + 2..i + 2 + len];
        match opt {
            53 if len == 1 => msg_type = data[0],
            60 if data.windows(9).any(|w| w == b"PXEClient") => is_pxe = true,
            93 if len >= 2 => arch = u16::from_be_bytes([data[0], data[1]]),
            _ => {}
        }
        i += 2 + len;
    }
    if !is_pxe || !matches!(msg_type, 1 | 3) {
        return None;
    }
    Some(PxeDhcpClient {
        xid,
        flags,
        chaddr,
        hlen,
        msg_type,
        arch,
    })
}

/// Builds a ProxyDHCP DHCPOFFER (2) or DHCPACK (5) pointing the PXE client at `server_ip`
/// and `bootfile` without assigning an IP lease (`yiaddr = 0.0.0.0`).
pub fn build_pxe_proxy_reply(req: &PxeDhcpClient, server_ip: Ipv4Addr, bootfile: &str) -> Vec<u8> {
    let mut out = vec![0u8; 240];
    out[0] = 2; // BOOTREPLY
    out[1] = 1; // Ethernet
    out[2] = req.hlen;
    out[4..8].copy_from_slice(&req.xid);
    out[10..12].copy_from_slice(&req.flags);
    // siaddr (next-server TFTP IP) at bytes 20..24
    out[20..24].copy_from_slice(&server_ip.octets());
    out[28..44].copy_from_slice(&req.chaddr);
    // Boot filename at bytes 108..236 (128 bytes max)
    let bf = bootfile.as_bytes();
    let bf_len = bf.len().min(127);
    out[108..108 + bf_len].copy_from_slice(&bf[..bf_len]);
    out[236..240].copy_from_slice(&DHCP_MAGIC);

    let reply_type = if req.msg_type == 1 { 2u8 } else { 5u8 }; // OFFER / ACK
    out.extend_from_slice(&[53, 1, reply_type]);
    let ip_octs = server_ip.octets();
    out.extend_from_slice(&[54, 4, ip_octs[0], ip_octs[1], ip_octs[2], ip_octs[3]]);
    out.extend_from_slice(&[60, 9]);
    out.extend_from_slice(b"PXEClient");
    out.push(255); // END
    out
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn run_proxy_dhcp_loop(
    socket: UdpSocket,
    server_ip: Ipv4Addr,
    running: Arc<AtomicBool>,
    hits: Arc<AtomicU64>,
    status: Arc<Mutex<String>>,
) {
    let mut buf = [0u8; 1500];
    while running.load(Ordering::Relaxed) {
        match socket.recv_from(&mut buf) {
            Ok((n, peer)) => {
                if let Some(req) = parse_pxe_dhcp_request(&buf[..n]) {
                    let bootfile = select_pxe_bootfile(req.arch);
                    let reply = build_pxe_proxy_reply(&req, server_ip, bootfile);
                    let dst = if peer.ip().is_unspecified() {
                        std::net::SocketAddr::from(([255, 255, 255, 255], 68))
                    } else {
                        peer
                    };
                    let _ = socket.send_to(&reply, dst);
                    hits.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
    let _ = status;
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn proxy_dhcp_parses_pxe_discover_and_builds_uefi_offer() {
        let mut pkt = vec![0u8; 240];
        pkt[0] = 1; // BOOTREQUEST
        pkt[2] = 6;
        pkt[4..8].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
        pkt[28..34].copy_from_slice(&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
        pkt[236..240].copy_from_slice(&DHCP_MAGIC);
        // Option 53 = DISCOVER (1), Option 60 = PXEClient, Option 93 = UEFI x64 (7)
        pkt.extend_from_slice(&[53, 1, 1, 60, 9]);
        pkt.extend_from_slice(b"PXEClient");
        pkt.extend_from_slice(&[93, 2, 0, 7, 255]);

        let parsed = parse_pxe_dhcp_request(&pkt).expect("valid PXE discover");
        assert_eq!(parsed.msg_type, 1);
        assert_eq!(parsed.arch, 7);
        assert_eq!(select_pxe_bootfile(parsed.arch), "EFI/BOOT/BOOTX64.EFI");
        assert_eq!(select_pxe_bootfile(11), "EFI/BOOT/BOOTAA64.EFI");
        assert_eq!(select_pxe_bootfile(0), "pxelinux.0");

        let reply = build_pxe_proxy_reply(
            &parsed,
            Ipv4Addr::new(192, 168, 1, 10),
            select_pxe_bootfile(parsed.arch),
        );
        assert_eq!(reply[0], 2);
        assert_eq!(&reply[16..20], &[0, 0, 0, 0]); // yiaddr MUST be 0.0.0.0
        assert_eq!(&reply[20..24], &[192, 168, 1, 10]);
        assert!(String::from_utf8_lossy(&reply[108..140]).starts_with("EFI/BOOT/BOOTX64.EFI"));
    }
}
