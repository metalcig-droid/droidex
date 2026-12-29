//! 같은 공유기에서 '무선 디버깅'이 켜진 폰의 주소를 찾는다.
//! adb에도 같은 기능이 있지만 폰의 알림을 한 번 놓치면 한동안 찾지 못해서, 필요할 때마다 폰에 직접 물어본다.
use socket2::SockRef;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::thread::sleep;
use std::time::{Duration, Instant};

const CONNECT: &[u8] = b"\x10_adb-tls-connect\x04_tcp\x05local\0";
const PAIRING: &[u8] = b"\x10_adb-tls-pairing\x04_tcp\x05local\0";
const PTR: u16 = 12;
const SRV: u16 = 33;

/// 일련번호가 `known`에 있는 폰들의 주소. 포트는 무선 디버깅이 켜질 때마다 바뀐다.
pub fn find_phones(known: &[String]) -> Vec<SocketAddr> {
    let names: Vec<String> = known.iter().map(|serial| format!("adb-{serial}-")).collect();
    find(CONNECT, &names)
}

/// 우리 QR 코드를 찍고 페어링을 기다리는 폰의 주소
pub fn find_pairing(name: &str) -> Vec<SocketAddr> {
    find(PAIRING, &[name.to_owned()])
}

/// `service`를 알리는 폰 중 응답에 `names`의 하나가 들어 있는 폰들의 주소
fn find(service: &[u8], names: &[String]) -> Vec<SocketAddr> {
    // 질문 1개, 유니캐스트 응답 요청(0x8000)
    let mut query = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    query.extend(service);
    query.extend(PTR.to_be_bytes());
    query.extend([0x80, 1]);

    // PC가 여러 네트워크에 연결돼 있을 수 있으므로 각각에 보낸다.
    let sockets: Vec<UdpSocket> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| {
            let IpAddr::V4(ip) = i.ip() else { return None };
            let socket = UdpSocket::bind((ip, 0)).ok()?;
            SockRef::from(&socket).set_multicast_if_v4(&ip).ok()?;
            socket.set_nonblocking(true).ok()?;
            socket.send_to(&query, "224.0.0.251:5353").ok()?;
            Some(socket)
        })
        .collect();

    let mut found = vec![];
    let mut buf = [0; 4096];
    let deadline = Instant::now() + Duration::from_millis(600);
    while Instant::now() < deadline {
        for socket in &sockets {
            while let Ok((len, from)) = socket.recv_from(&mut buf) {
                if let Some(port) = phone_port(&buf[..len], names) {
                    let addr = SocketAddr::new(from.ip(), port);
                    if !found.contains(&addr) {
                        found.push(addr);
                    }
                }
            }
        }
        sleep(Duration::from_millis(20));
    }
    found
}

/// 찾는 이름(연결은 `adb-일련번호-xxxxxx`)의 응답이면 접속할 포트를 돌려준다.
fn phone_port(packet: &[u8], names: &[String]) -> Option<u16> {
    if !names.iter().any(|name| packet.windows(name.len()).any(|w| w == name.as_bytes())) {
        return None;
    }
    let u16_at = |i: usize| Some(u16::from_be_bytes(packet.get(i..i + 2)?.try_into().ok()?));
    let mut pos = 12;
    for _ in 0..u16_at(4)? {
        pos = skip_name(packet, pos)? + 4;
    }
    for _ in 0..u32::from(u16_at(6)?) + u32::from(u16_at(8)?) + u32::from(u16_at(10)?) {
        pos = skip_name(packet, pos)?;
        // 종류 2, 클래스 2, 유효 시간 4, 길이 2바이트. SRV의 내용은 우선순위 2, 가중치 2, 포트 2바이트로 시작한다.
        if u16_at(pos)? == SRV {
            return u16_at(pos + 14);
        }
        pos += 10 + usize::from(u16_at(pos + 8)?);
    }
    None
}

fn skip_name(packet: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        match *packet.get(pos)? {
            0 => return Some(pos + 1),
            // 앞에 나온 이름을 가리키는 2바이트 표시로 끝난다.
            0xc0.. => return Some(pos + 2),
            len => pos += 1 + usize::from(len),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_port_of_known_phone_only() {
        // SM-F766N의 실제 응답에서 앞부분의 구조를 따왔다: PTR, AAAA, SRV
        let mut packet = b"\0\0\x84\0\0\0\0\x01\0\0\0\x02".to_vec();
        packet.extend(CONNECT);
        packet.extend(b"\0\x0c\0\x01\0\0\x11\x94\0\x19\x16adb-R3CX00TESTK-Btl7eU\xc0\x0c");
        packet.extend(b"\x10Android_TEST0000\xc0\x22\0\x1c\x80\x01\0\0\0x\0\x10\xfe\x80\0\0\0\0\0\0\0\0\0\0\0\0\0\x01");
        packet.extend(b"\xc0\x33\0\x21\x80\x01\0\0\0x\0\x08\0\0\0\0\x99\x8d\xc0\x4c");
        assert_eq!(phone_port(&packet, &["adb-R3CX00TESTK-".into()]), Some(39309));
        assert_eq!(phone_port(&packet, &["adb-R3CX00TEST-".into()]), None);
        assert_eq!(phone_port(&packet[..90], &["adb-R3CX00TESTK-".into()]), None);
    }
}
