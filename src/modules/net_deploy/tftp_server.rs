use super::http_server::safe_join_rel;
use crate::modules::platform::lock_mut;
use std::fs::File;
use std::io::Read;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TftpRequest {
    pub filename: String,
    pub blksize: usize,
    pub want_tsize: bool,
    pub windowsize: usize,
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn parse_tftp_rrq_full(packet: &[u8]) -> Option<TftpRequest> {
    if packet.len() < 4 || packet[0] != 0 || packet[1] != 1 {
        return None;
    }
    let fields: Vec<&str> = packet[2..]
        .split(|&b| b == 0)
        .filter_map(|s| std::str::from_utf8(s).ok())
        .collect();
    let filename = fields.first()?.to_string();
    if filename.is_empty() || filename.contains("..") {
        return None;
    }
    let mut blksize = 512usize;
    let mut want_tsize = false;
    let mut windowsize = 1usize;
    // RFC 2347/2348/2349/7440 options follow after filename (0) and mode (1)
    let mut i = 2;
    while i + 1 < fields.len() {
        let key = fields[i].to_ascii_lowercase();
        let val = fields[i + 1];
        if key == "blksize" {
            if let Ok(n) = val.parse::<usize>() {
                blksize = n.clamp(512, 1468);
            }
        } else if key == "tsize" {
            want_tsize = true;
        } else if key == "windowsize" {
            if let Ok(n) = val.parse::<usize>() {
                windowsize = n.clamp(1, 16);
            }
        }
        i += 2;
    }
    Some(TftpRequest {
        filename,
        blksize,
        want_tsize,
        windowsize,
    })
}

#[cfg(test)]
pub fn parse_tftp_rrq(packet: &[u8]) -> Option<String> {
    parse_tftp_rrq_full(packet).map(|r| r.filename)
}

const MAX_CONCURRENT_TFTP: usize = 16;

pub(super) fn send_tftp_error(
    socket: &UdpSocket,
    peer: std::net::SocketAddr,
    code: u16,
    msg: &str,
) {
    let mut pkt = Vec::with_capacity(5 + msg.len());
    pkt.extend_from_slice(&[0, 5]); // ERROR opcode
    pkt.extend_from_slice(&code.to_be_bytes());
    pkt.extend_from_slice(msg.as_bytes());
    pkt.push(0);
    let _ = socket.send_to(&pkt, peer);
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn run_tftp_loop(
    socket: UdpSocket,
    root: PathBuf,
    running: Arc<AtomicBool>,
    hits: Arc<AtomicU64>,
    status: Arc<Mutex<String>>,
) {
    let active = Arc::new(AtomicUsize::new(0));
    let mut buf = [0u8; 1024];
    while running.load(Ordering::Relaxed) {
        match socket.recv_from(&mut buf) {
            Ok((n, peer)) => {
                if let Some(req) = parse_tftp_rrq_full(&buf[..n]) {
                    if active.load(Ordering::Relaxed) >= MAX_CONCURRENT_TFTP {
                        send_tftp_error(&socket, peer, 0, "Server busy");
                        continue;
                    }
                    match safe_join_rel(&root, &req.filename) {
                        Some(path) if path.is_file() => {
                            hits.fetch_add(1, Ordering::Relaxed);
                            active.fetch_add(1, Ordering::Relaxed);
                            let act = Arc::clone(&active);
                            crate::modules::platform::spawn_bg(Box::new(move || {
                                let _ = serve_tftp_file(
                                    path,
                                    peer,
                                    req.blksize,
                                    req.want_tsize,
                                    req.windowsize,
                                );
                                act.fetch_sub(1, Ordering::Relaxed);
                            }));
                        }
                        _ => send_tftp_error(&socket, peer, 1, "File not found"),
                    }
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
    running.store(false, Ordering::SeqCst);
    {
        let mut s = lock_mut(&status);
        *s = "Máy chủ PXE TFTP đã dừng.".to_string();
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn serve_tftp_file(
    path: PathBuf,
    peer: std::net::SocketAddr,
    blksize: usize,
    want_tsize: bool,
    windowsize: usize,
) -> std::io::Result<()> {
    let bind_addr = if peer.ip().is_loopback() {
        "127.0.0.1:0"
    } else {
        "0.0.0.0:0"
    };
    let sock = UdpSocket::bind(bind_addr)?;
    #[cfg(test)]
    sock.set_read_timeout(Some(Duration::from_millis(80)))?;
    #[cfg(not(test))]
    sock.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut file = File::open(&path)?;
    let file_size = file.metadata()?.len();
    let mut ack_buf = [0u8; 64];
    let win = windowsize.clamp(1, 16);

    // RFC 2347/7440 OACK handshake when client negotiates blksize, tsize, or windowsize
    if blksize != 512 || want_tsize || win > 1 {
        let mut oack = vec![0u8, 6u8]; // OACK opcode
        if blksize != 512 {
            oack.extend_from_slice(b"blksize\0");
            oack.extend_from_slice(blksize.to_string().as_bytes());
            oack.push(0);
        }
        if want_tsize {
            oack.extend_from_slice(b"tsize\0");
            oack.extend_from_slice(file_size.to_string().as_bytes());
            oack.push(0);
        }
        if win > 1 {
            oack.extend_from_slice(b"windowsize\0");
            oack.extend_from_slice(win.to_string().as_bytes());
            oack.push(0);
        }
        let mut oack_ok = false;
        for _ in 0..4 {
            sock.send_to(&oack, peer)?;
            if let Ok((an, from)) = sock.recv_from(&mut ack_buf) {
                if from == peer
                    && an >= 4
                    && ack_buf[0] == 0
                    && ack_buf[1] == 4
                    && ack_buf[2] == 0
                    && ack_buf[3] == 0
                {
                    oack_ok = true;
                    break;
                }
            }
        }
        if !oack_ok {
            return Ok(());
        }
    }

    let mut block_num: u16 = 1;
    let mut data_buf = vec![0u8; blksize];

    loop {
        // Fill up to `win` packets per RFC 7440 window
        let mut window: Vec<(u16, Vec<u8>, bool)> = Vec::with_capacity(win);
        let mut reached_eof = false;
        for _ in 0..win {
            let n = file.read(&mut data_buf)?;
            let mut pkt = Vec::with_capacity(4 + n);
            pkt.extend_from_slice(&[0, 3]); // DATA opcode
            pkt.extend_from_slice(&block_num.to_be_bytes());
            pkt.extend_from_slice(&data_buf[..n]);
            let is_last = n < blksize;
            window.push((block_num, pkt, is_last));
            block_num = block_num.wrapping_add(1);
            if is_last {
                reached_eof = true;
                break;
            }
        }
        let last_blk = window.last().map(|w| w.0).unwrap_or(0);
        let mut acked = false;
        for _ in 0..4 {
            for (_, pkt, _) in &window {
                sock.send_to(pkt, peer)?;
            }
            if let Ok((an, from)) = sock.recv_from(&mut ack_buf) {
                if from == peer
                    && an >= 4
                    && ack_buf[0] == 0
                    && ack_buf[1] == 4
                    && u16::from_be_bytes([ack_buf[2], ack_buf[3]]) == last_blk
                {
                    acked = true;
                    break;
                }
            }
        }
        if !acked || reached_eof {
            break;
        }
    }
    Ok(())
}
