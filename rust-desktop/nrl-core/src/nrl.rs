use std::fmt;

pub const NRL_HEADER_LEN: usize = 48;
pub const NRL_DEVICE_MODE: u8 = 110;
pub const NRL_CPUID_UNUSED: [u8; 4] = [0, 0, 0, 0];

// NRL Type 12 header extension (packet[32] = sub_channel, packet[33] = ctrl_bits)
pub const NRL_SUBCH_SCI: u8 = 0;
pub const NRL_SUBCH_CW: u8 = 253;
pub const NRL_SUBCH_CTRL: u8 = 254;
pub const NRL_CTRL_CMD_DIR_REQ: u8 = 0x10;
pub const NRL_CTRL_CMD_DIR_RESP: u8 = 0x11;

pub const NRL_CW_CMD_TEXT: u8 = 0x01;
pub const NRL_CW_CMD_ABORT: u8 = 0x02;
pub const NRL_CW_CMD_CONFIG: u8 = 0x03;
pub const NRL_CW_CMD_TIMED: u8 = 0x04;
pub const NRL_CW_CMD_DIRECT: u8 = 0x05;
pub const NRL_CW_CMD_STATUS_REQ: u8 = 0x10;
pub const NRL_CW_CMD_STATUS_RESP: u8 = 0x11;

pub const NRL_CTRL_DTR: u8 = 0x01;
pub const NRL_CTRL_RTS: u8 = 0x02;
pub const NRL_CTRL_CTS: u8 = 0x04;
pub const NRL_CTRL_DSR: u8 = 0x08;
pub const NRL_CTRL_DCD: u8 = 0x10;
pub const NRL_CTRL_RI: u8 = 0x20;
pub const NRL_CTRL_PTT: u8 = 0x40;
pub const NRL_CTRL_VALID: u8 = 0x80;

#[derive(Clone, Debug)]
pub struct NrlPacket {
    pub version: [u8; 4],
    pub length: u16,
    pub cpuid: [u8; 4],
    pub packet_type: u8,
    pub status: u8,
    pub count: u16,
    pub callsign: [u8; 6],
    pub ssid: u8,
    pub dev_mode: u8,
    pub sub_channel: u8,
    pub ctrl_bits: u8,
    pub data: Vec<u8>,
}

impl NrlPacket {
    pub fn encode(&self) -> Vec<u8> {
        let total = NRL_HEADER_LEN + self.data.len();
        let mut packet = vec![0_u8; total];
        packet[0..4].copy_from_slice(&self.version);
        packet[4..6].copy_from_slice(&(total as u16).to_be_bytes());
        packet[6..10].copy_from_slice(&self.cpuid);
        packet[20] = self.packet_type;
        packet[21] = self.status;
        packet[22..24].copy_from_slice(&self.count.to_be_bytes());
        packet[24..30].copy_from_slice(&self.callsign);
        packet[30] = self.ssid;
        packet[31] = self.dev_mode;
        if self.packet_type == 12 {
            packet[32] = self.sub_channel;
            packet[33] = self.ctrl_bits;
        }
        packet[48..].copy_from_slice(&self.data);
        packet
    }

    pub fn decode(input: &[u8]) -> Result<Self, String> {
        if input.len() < NRL_HEADER_LEN {
            return Err("packet too short".into());
        }

        let version: [u8; 4] = input[0..4]
            .try_into()
            .map_err(|_| "invalid version header".to_string())?;
        if &version != b"NRL2" {
            return Err("invalid NRL2 magic".into());
        }

        let length = u16::from_be_bytes([input[4], input[5]]);
        let cpuid = input[6..10]
            .try_into()
            .map_err(|_| "invalid cpuid".to_string())?;
        let packet_type = input[20];
        let status = input[21];
        let count = u16::from_be_bytes([input[22], input[23]]);
        let callsign = input[24..30]
            .try_into()
            .map_err(|_| "invalid callsign".to_string())?;

        Ok(Self {
            version,
            length,
            cpuid,
            packet_type,
            status,
            count,
            callsign,
            ssid: input[30],
            dev_mode: input[31],
            sub_channel: input[32],
            ctrl_bits: input[33],
            data: input[48..].to_vec(),
        })
    }

    pub fn voice_frame(callsign: &str, ssid: u8, frame: Vec<u8>) -> Self {
        let mut cs = [0_u8; 6];
        for (slot, byte) in cs.iter_mut().zip(callsign.as_bytes().iter().copied()) {
            *slot = byte;
        }

        Self {
            version: *b"NRL2",
            length: (NRL_HEADER_LEN + frame.len()) as u16,
            cpuid: NRL_CPUID_UNUSED,
            packet_type: 1,
            status: 1,
            count: 0,
            callsign: cs,
            ssid,
            dev_mode: NRL_DEVICE_MODE,
            sub_channel: 0,
            ctrl_bits: 0,
            data: frame,
        }
    }

    /// type=8：Opus 语音帧（16kHz / 20ms / VOIP，见 `crate::opus`）。
    pub fn voice_frame_opus(callsign: &str, ssid: u8, frame: Vec<u8>) -> Self {
        let mut cs = [0_u8; 6];
        for (slot, byte) in cs.iter_mut().zip(callsign.as_bytes().iter().copied()) {
            *slot = byte;
        }

        Self {
            version: *b"NRL2",
            length: (NRL_HEADER_LEN + frame.len()) as u16,
            cpuid: NRL_CPUID_UNUSED,
            packet_type: 8,
            status: 1,
            count: 0,
            callsign: cs,
            ssid,
            dev_mode: NRL_DEVICE_MODE,
            sub_channel: 0,
            ctrl_bits: 0,
            data: frame,
        }
    }

    pub fn heartbeat(callsign: &str, ssid: u8) -> Self {
        Self::base_packet(callsign, ssid, 2, Vec::new())
    }

    pub fn text_message(callsign: &str, ssid: u8, data: Vec<u8>) -> Self {
        Self::base_packet(callsign, ssid, 5, data)
    }

    pub fn at_message(callsign: &str, ssid: u8, data: Vec<u8>) -> Self {
        Self::base_packet(callsign, ssid, 11, data)
    }

    pub fn serial_tunnel(callsign: &str, ssid: u8, data: Vec<u8>) -> Self {
        Self::serial_tunnel_ext(callsign, ssid, 0, 0, data)
    }

    pub fn serial_tunnel_ext(
        callsign: &str,
        ssid: u8,
        sub_channel: u8,
        ctrl_bits: u8,
        data: Vec<u8>,
    ) -> Self {
        let mut pkt = Self::base_packet(callsign, ssid, 12, data);
        pkt.sub_channel = sub_channel;
        pkt.ctrl_bits = ctrl_bits;
        pkt
    }

    pub fn callsign_string(&self) -> String {
        String::from_utf8_lossy(&self.callsign)
            .trim_matches(char::from(0))
            .trim_matches(char::from(13))
            .to_string()
    }

    fn base_packet(callsign: &str, ssid: u8, packet_type: u8, data: Vec<u8>) -> Self {
        let mut cs = [0_u8; 6];
        for (slot, byte) in cs.iter_mut().zip(callsign.as_bytes().iter().copied()) {
            *slot = byte;
        }

        Self {
            version: *b"NRL2",
            length: (NRL_HEADER_LEN + data.len()) as u16,
            cpuid: NRL_CPUID_UNUSED,
            packet_type,
            status: 1,
            count: 0,
            callsign: cs,
            ssid,
            dev_mode: NRL_DEVICE_MODE,
            sub_channel: 0,
            ctrl_bits: 0,
            data,
        }
    }
}

impl fmt::Display for NrlPacket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let callsign = self.callsign_string();
        write!(
            f,
            "NRL2 type={} callsign={}-{} len={} payload={}",
            self.packet_type,
            callsign,
            self.ssid,
            self.length,
            self.data.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_tunnel_uses_type_12_total_length_and_raw_payload() {
        let civ = vec![0xFE, 0xFE, 0x5E, 0xE0, 0x03, 0xFD];
        let packet = NrlPacket::serial_tunnel("BG4QG", 110, civ.clone());
        let encoded = packet.encode();

        assert_eq!(encoded.len(), NRL_HEADER_LEN + civ.len());
        assert_eq!(&encoded[0..4], b"NRL2");
        assert_eq!(u16::from_be_bytes([encoded[4], encoded[5]]), (NRL_HEADER_LEN + civ.len()) as u16);
        assert_eq!(encoded[20], 12);

        let decoded = NrlPacket::decode(&encoded).expect("decode serial tunnel packet");
        assert_eq!(decoded.packet_type, 12);
        assert_eq!(decoded.callsign_string(), "BG4QG");
        assert_eq!(decoded.ssid, 110);
        assert_eq!(decoded.sub_channel, 0);
        assert_eq!(decoded.ctrl_bits, 0);
        assert_eq!(decoded.data, civ);
    }

    #[test]
    fn serial_tunnel_ext_encodes_subchannel_and_ctrl_bits() {
        let cmd = b"C2\r".to_vec();
        let ctrl = NRL_CTRL_VALID | NRL_CTRL_RTS | NRL_CTRL_PTT;
        let pkt = NrlPacket::serial_tunnel_ext("BH4RPN", 110, 1, ctrl, cmd.clone());
        let wire = pkt.encode();
        assert_eq!(wire[32], 1);
        assert_eq!(wire[33], ctrl);
        let decoded = NrlPacket::decode(&wire).expect("decode ext packet");
        assert_eq!(decoded.sub_channel, 1);
        assert_eq!(decoded.ctrl_bits, ctrl);
        assert_eq!(decoded.data, cmd);

        // Control-only empty payload packet
        let empty = NrlPacket::serial_tunnel_ext("BH4RPN", 110, 0, NRL_CTRL_VALID | NRL_CTRL_DTR, vec![]);
        let ewire = empty.encode();
        assert_eq!(ewire.len(), NRL_HEADER_LEN);
        let edec = NrlPacket::decode(&ewire).expect("decode control-only");
        assert_eq!(edec.sub_channel, 0);
        assert_eq!(edec.ctrl_bits, NRL_CTRL_VALID | NRL_CTRL_DTR);
        assert!(edec.data.is_empty());
    }
}
