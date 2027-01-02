use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub struct HomebrewConfig {
    pub essid: u32,
    pub callsign: String,
    pub rx_frequency: u32,
    pub tx_frequency: u32,
    pub tx_power: u8,
    pub color_code: u8,
    pub latitude: f64,
    pub longitude: f64,
    pub height: u16,
    pub location: String,
    pub description: String,
    pub slots: String,
    pub url: String,
    pub software_id: String,
    pub package_id: String,
}

impl HomebrewConfig {
    pub fn new(essid: u32, callsign: String, color_code: u8) -> Self {
        Self {
            essid,
            callsign,
            rx_frequency: 433_800_000,
            tx_frequency: 438_800_000,
            tx_power: 1,
            color_code,
            latitude: 0.0,
            longitude: 0.0,
            height: 0,
            location: "China".into(),
            description: "MMDVM".into(),
            slots: "3".into(),
            url: "www.qrz.com".into(),
            software_id: "20250101_Pi-Star".into(),
            package_id: "MMDVM_MMDVM_HS_Dual_Hat".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomebrewPacket {
    Ack(Vec<u8>),
    Pong,
    Nak,
    MasterClosed,
    Dmrd(Vec<u8>),
}

pub fn essid(dmr_id: u32, extension: u8) -> Result<u32, String> {
    if extension > 100 {
        return Err(format!("ESSID 扩展超出范围 (0-100): {extension}"));
    }
    if extension == 0 {
        return Ok(dmr_id);
    }
    let val = (dmr_id as u64) * 100 + (extension as u64) - 1;
    if val > u32::MAX as u64 {
        return Err("ESSID overflow".into());
    }
    Ok(val as u32)
}

pub fn rptl(essid: u32) -> Vec<u8> {
    tagged(b"RPTL", essid)
}

pub fn rptk(essid: u32, salt: &[u8], password: &str) -> Result<Vec<u8>, String> {
    if salt.len() != 4 {
        return Err("Salt must contain four bytes".into());
    }
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(password.as_bytes());
    let digest = hasher.finalize();
    let mut out = tagged(b"RPTK", essid);
    out.extend_from_slice(&digest);
    Ok(out)
}

pub fn rptc(config: &HomebrewConfig) -> Vec<u8> {
    let mut packet = tagged(b"RPTC", config.essid);
    packet.extend_from_slice(&fixed(&config.callsign, 8));
    packet.extend_from_slice(&fixed(&format!("{:09}", config.rx_frequency), 9));
    packet.extend_from_slice(&fixed(&format!("{:09}", config.tx_frequency), 9));
    packet.extend_from_slice(&fixed(&format!("{:02}", config.tx_power), 2));
    packet.extend_from_slice(&fixed(&format!("{:02}", config.color_code), 2));
    packet.extend_from_slice(&fixed(&decimal(config.latitude, 8), 8));
    packet.extend_from_slice(&fixed(&decimal(config.longitude, 9), 9));
    packet.extend_from_slice(&fixed(&format!("{:03}", config.height), 3));
    packet.extend_from_slice(&fixed(&config.location, 20));
    packet.extend_from_slice(&fixed(&config.description, 19));
    packet.extend_from_slice(&fixed(&config.slots, 1));
    packet.extend_from_slice(&fixed(&config.url, 124));
    packet.extend_from_slice(&fixed(&config.software_id, 40));
    packet.extend_from_slice(&fixed(&config.package_id, 40));
    packet
}

pub fn rpt_ping(essid: u32) -> Vec<u8> {
    tagged(b"RPTPING", essid)
}

pub fn rpt_close(essid: u32) -> Vec<u8> {
    tagged(b"RPTCL", essid)
}

pub fn rpt_options(essid: u32, options: &str) -> Result<Vec<u8>, String> {
    let bytes = options.as_bytes();
    if bytes.len() > 65_499 {
        return Err("Options packet is too large".into());
    }
    let mut out = tagged(b"RPTO", essid);
    out.extend_from_slice(bytes);
    Ok(out)
}

pub fn parse(data: &[u8]) -> Result<HomebrewPacket, String> {
    if (data.len() == 6 || data.len() == 10) && &data[..6] == b"RPTACK" {
        let salt = if data.len() == 10 {
            data[6..10].to_vec()
        } else {
            Vec::new()
        };
        Ok(HomebrewPacket::Ack(salt))
    } else if data.len() == 11 && &data[..7] == b"MSTPONG" {
        Ok(HomebrewPacket::Pong)
    } else if data.len() == 10 && &data[..6] == b"MSTNAK" {
        Ok(HomebrewPacket::Nak)
    } else if data.len() == 9 && &data[..5] == b"MSTCL" {
        Ok(HomebrewPacket::MasterClosed)
    } else if data.len() == 55 && &data[..4] == b"DMRD" {
        Ok(HomebrewPacket::Dmrd(data.to_vec()))
    } else if data.len() == 53 && &data[..4] == b"DMRD" {
        let mut padded = Vec::with_capacity(55);
        padded.extend_from_slice(data);
        padded.extend_from_slice(&[0, 0]);
        Ok(HomebrewPacket::Dmrd(padded))
    } else {
        Err("Malformed Homebrew packet".into())
    }
}

fn tagged(tag: &[u8], essid: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(tag.len() + 4);
    out.extend_from_slice(tag);
    out.extend_from_slice(&essid.to_be_bytes());
    out
}

fn fixed(value: &str, count: usize) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = vec![0x20u8; count];
    let n = bytes.len().min(count);
    out[..n].copy_from_slice(&bytes[..n]);
    out
}

fn decimal(value: f64, width: usize) -> String {
    let s = format!("{value:0width$.6}", width = width);
    s.chars().take(width).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> HomebrewConfig {
        HomebrewConfig {
            essid: 123_456_789,
            callsign: "N0CALL".into(),
            rx_frequency: 446_000_000,
            tx_frequency: 446_000_000,
            tx_power: 1,
            color_code: 1,
            latitude: 0.0,
            longitude: 0.0,
            height: 0,
            location: "Testville".into(),
            description: "Test description".into(),
            slots: "4".into(),
            url: "https://example.test".into(),
            software_id: "PTTApp".into(),
            package_id: "PTTInfra".into(),
        }
    }

    #[test]
    fn fixed_login_key_ping_options_and_close_vectors_match_reference() {
        assert_eq!(hex::encode(rptl(0x01020304)), "5250544c01020304");
        assert_eq!(
            hex::encode(rptk(0x01020304, &[1, 2, 3, 4], "password").unwrap()),
            "5250544b010203041997b5f6ba7ebe3775b0f09c0c3623f2b6ac0f5ff95926770a0e2922437c36e7"
        );
        assert_eq!(hex::encode(rpt_ping(0x01020304)), "52505450494e4701020304");
        assert_eq!(hex::encode(rpt_close(0x01020304)), "525054434c01020304");
        let mut expected_opts = b"RPTO".to_vec();
        expected_opts.extend_from_slice(&[1, 2, 3, 4]);
        expected_opts.extend_from_slice(b"TS2=2601");
        assert_eq!(rpt_options(0x01020304, "TS2=2601").unwrap(), expected_opts);
    }

    #[test]
    fn configuration_has_exact_size_offsets_and_padding() {
        let packet = rptc(&test_config());
        assert_eq!(packet.len(), 302);
        assert_eq!(&packet[8..16], b"N0CALL  ");
        assert_eq!(&packet[16..38], b"4460000004460000000101");
        assert_eq!(&packet[38..58], b"0.00000000.000000000");
        assert_eq!(&packet[58..78], b"Testville           ");
        assert_eq!(&packet[78..97], b"Test description   ");

        let mut trunc = test_config();
        trunc.callsign = "ABCDEFGHIJK".into();
        trunc.location = "L".repeat(30);
        trunc.description = "D".repeat(30);
        let p2 = rptc(&trunc);
        assert_eq!(&p2[8..16], b"ABCDEFGH");
        assert_eq!(p2[58..78].iter().filter(|&&b| b == b'L').count(), 20);
        assert_eq!(p2[78..97].iter().filter(|&&b| b == b'D').count(), 19);
    }

    #[test]
    fn default_configuration_matches_brandmeister_fields() {
        let mut cfg = HomebrewConfig::new(4_600_552, "BH4RPN".into(), 1);
        cfg.latitude = -12.3456;
        cfg.longitude = -123.4567;
        let packet = rptc(&cfg);
        assert_eq!(packet.len(), 302);
        assert_eq!(&packet[16..34], b"433800000438800000");
        assert_eq!(&packet[38..55], b"-12.3456-123.4567");
        assert_eq!(&packet[97..98], b"3");
        assert_eq!(std::str::from_utf8(&packet[98..222]).unwrap().trim(), "www.qrz.com");
        assert_eq!(
            std::str::from_utf8(&packet[222..262]).unwrap().trim(),
            "20250101_Pi-Star"
        );
        assert_eq!(
            std::str::from_utf8(&packet[262..302]).unwrap().trim(),
            "MMDVM_MMDVM_HS_Dual_Hat"
        );
    }

    #[test]
    fn essid_mapping_and_overflow() {
        assert_eq!(essid(3_201_234, 0).unwrap(), 3_201_234);
        assert_eq!(essid(3_201_234, 1).unwrap(), 320_123_400);
        assert_eq!(essid(3_201_234, 2).unwrap(), 320_123_401);
        assert_eq!(essid(3_201_234, 100).unwrap(), 320_123_499);
        assert!(essid(u32::MAX, 1).is_err());
    }

    #[test]
    fn parse_valid_and_reject_malformed() {
        assert_eq!(
            parse(&hex::decode("52505441434b01020304").unwrap()).unwrap(),
            HomebrewPacket::Ack(vec![1, 2, 3, 4])
        );
        assert_eq!(parse(b"RPTACK").unwrap(), HomebrewPacket::Ack(vec![]));
        assert_eq!(parse(b"MSTPONG\x01\x02\x03\x04").unwrap(), HomebrewPacket::Pong);
        assert_eq!(parse(b"MSTNAK\x01\x02\x03\x04").unwrap(), HomebrewPacket::Nak);
        assert_eq!(
            parse(b"MSTCL\x01\x02\x03\x04").unwrap(),
            HomebrewPacket::MasterClosed
        );
        let mut voice = b"DMRD".to_vec();
        voice.extend(std::iter::repeat(0x5a).take(51));
        assert_eq!(parse(&voice).unwrap(), HomebrewPacket::Dmrd(voice.clone()));
        let mut legacy = b"DMRD".to_vec();
        legacy.extend(std::iter::repeat(0x5a).take(49));
        let mut padded = legacy.clone();
        padded.extend_from_slice(&[0, 0]);
        assert_eq!(parse(&legacy).unwrap(), HomebrewPacket::Dmrd(padded));

        let malformed: Vec<Vec<u8>> = vec![
            vec![],
            b"RPTAC".to_vec(),
            b"MSTPONG\x01\x02\x03".to_vec(),
            b"MSTPONG\x01\x02\x03\x04\x05".to_vec(),
            b"MSTNAK".to_vec(),
            b"MSTNAK\x01\x02\x03\x04\x05".to_vec(),
            b"MSTCL".to_vec(),
            b"MSTCL\x01\x02\x03\x04\x05".to_vec(),
            b"DMRD".to_vec(),
            [b"DMRD".as_slice(), &[0u8; 50]].concat(),
            [b"DMRD".as_slice(), &[0u8; 52]].concat(),
            b"UNKNOWN".to_vec(),
        ];
        for bad in malformed {
            assert!(parse(&bad).is_err(), "accepted malformed len={}", bad.len());
        }
        assert!(rptk(1, &[1, 2, 3], "x").is_err());
        assert!(rpt_options(1, &"x".repeat(65_500)).is_err());
    }
}
