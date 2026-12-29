//! 케이블 없이 처음 연결하기: 폰의 'QR 코드로 기기 페어링'으로 찍을 코드를 만든다.
use qrcodegen::{QrCode, QrCodeEcc};

pub struct Pairing {
    /// 폰이 코드를 찍은 뒤 공유기에 알리는 이름. 이 이름을 보고 우리 코드를 찍은 폰을 찾는다.
    pub name: String,
    pub password: String,
    pub qr: QrCode,
}

impl Pairing {
    pub fn new() -> Result<Self, String> {
        let name = format!("droidex-{}", random_text(8)?);
        let password = random_text(12)?;
        let qr = QrCode::encode_text(&format!("WIFI:T:ADB;S:{name};P:{password};;"), QrCodeEcc::Medium).map_err(|e| e.to_string())?;
        Ok(Self { name, password, qr })
    }
}

fn random_text(len: usize) -> Result<String, String> {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = vec![0; len];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| LETTERS[usize::from(b % 32)] as char).collect())
}

/// `Successfully paired to 192.168.0.10:37123 [guid=adb-R3CX00TESTK-Btl7eU]`에서 폰의 일련번호를 찾는다.
pub fn paired_serial(output: &str) -> Option<&str> {
    let guid = output.split_once("guid=adb-")?.1.split(']').next()?;
    guid.rsplit_once('-').map(|(serial, _)| serial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_new_code_each_time() {
        let (a, b) = (Pairing::new().unwrap(), Pairing::new().unwrap());
        assert!(a.name != b.name && a.password != b.password);
        assert_eq!((a.name.len(), a.password.len()), (16, 12));
    }

    #[test]
    fn reads_serial_of_paired_phone() {
        let out = "Successfully paired to 192.168.0.10:37123 [guid=adb-R3CX00TESTK-Btl7eU]\n";
        assert_eq!(paired_serial(out), Some("R3CX00TESTK"));
        assert_eq!(paired_serial("Failed: Wrong password or connection was dropped."), None);
    }
}
