/*
 * DMR frame, BPTC, Golay, Reed-Solomon and CRC encoding.
 * Copyright (C) 2012 Ian Wraith; 2015,2016 Jonathan Naylor G4KLX;
 * 2018 Andy Uribe CA6JAU; 2019-2021 Doug McLain; 2026 PTTApp contributors.
 * Ported from DroidStar revision 978cf0bd3e007806d9ab340f11201294ce805053.
 * GPL-3.0-or-later; see the accompanying license notices.
 */

pub const DMRD_BYTE_COUNT: usize = 55;

#[derive(Clone, Debug)]
pub struct DmrFrameParams {
    pub source_id: u32,
    pub destination_id: u32,
    pub repeater_id: u32,
    pub stream_id: u32,
    pub slot: u8,
    pub color_code: u8,
    pub is_group_call: bool,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct DmrDFrame {
    pub sequence: u8,
    pub source_id: u32,
    pub destination_id: u32,
    pub repeater_id: u32,
    pub stream_id: u32,
    pub slot: u8,
    pub is_group_call: bool,
    pub data_type: u8,
    pub is_voice: bool,
    pub is_header: bool,
    pub is_end_of_transmission: bool,
    pub ber: u8,
    pub rssi: u8,
    pub payload: [u8; 33],
    pub ambe_frames: [[u8; 9]; 3],
}

impl DmrDFrame {
    pub fn parse(packet: &[u8]) -> Result<Self, String> {
        if packet.len() != DMRD_BYTE_COUNT {
            return Err(format!("Invalid DMRD length {}", packet.len()));
        }
        if &packet[..4] != b"DMRD" {
            return Err("Invalid DMRD signature".into());
        }
        let control = packet[15];
        let data_type = control & 0x0f;
        let data_sync = (control & 0x20) != 0;
        let mut payload = [0u8; 33];
        payload.copy_from_slice(&packet[20..53]);

        let mut ambe = [0u8; 27];
        ambe[..14].copy_from_slice(&payload[..14]);
        ambe[13] = (payload[13] & 0xf0) | (payload[19] & 0x0f);
        ambe[14..27].copy_from_slice(&payload[20..33]);

        let mut f0 = [0u8; 9];
        let mut f1 = [0u8; 9];
        let mut f2 = [0u8; 9];
        f0.copy_from_slice(&ambe[0..9]);
        f1.copy_from_slice(&ambe[9..18]);
        f2.copy_from_slice(&ambe[18..27]);

        Ok(Self {
            sequence: packet[4],
            source_id: read_u24(packet, 5),
            destination_id: read_u24(packet, 8),
            repeater_id: u32::from_be_bytes([packet[11], packet[12], packet[13], packet[14]]),
            stream_id: u32::from_le_bytes([packet[16], packet[17], packet[18], packet[19]]),
            slot: if (control & 0x80) == 0 { 1 } else { 2 },
            is_group_call: (control & 0x40) == 0,
            data_type,
            is_voice: !data_sync,
            is_header: data_sync && data_type == 1,
            is_end_of_transmission: data_sync && data_type == 2,
            ber: packet[53],
            rssi: packet[54],
            payload,
            ambe_frames: [f0, f1, f2],
        })
    }
}

const SYNC_MASK: [u8; 7] = [0x0f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xf0];
const AUDIO_SYNC: [u8; 7] = [0x07, 0xf7, 0xd5, 0xdd, 0x57, 0xdf, 0xd0];
const DATA_SYNC: [u8; 7] = [0x0d, 0x5d, 0x7f, 0x77, 0xfd, 0x75, 0x70];

pub fn voice_lc_header(params: &DmrFrameParams) -> Result<[u8; 55], String> {
    validate(params)?;
    let mut payload = [0u8; 33];
    apply_sync(&DATA_SYNC, &mut payload);
    encode_full_lc(&mut payload, 1, 0x96, params);
    Ok(dmrd(&payload, 0, 0x21, params))
}

pub fn voice_burst(
    ambe: &[u8; 27],
    burst: u8,
    sequence: u8,
    params: &DmrFrameParams,
) -> Result<[u8; 55], String> {
    if burst > 5 {
        return Err(format!("Invalid burst {burst}"));
    }
    validate(params)?;
    let mut payload = [0u8; 33];
    payload[0..13].copy_from_slice(&ambe[0..13]);
    payload[13] = ambe[13] & 0xf0;
    payload[19] = ambe[13] & 0x0f;
    payload[20..33].copy_from_slice(&ambe[14..27]);
    if burst == 0 {
        apply_sync(&AUDIO_SYNC, &mut payload);
    } else {
        embed_lc(&mut payload, burst, params);
    }
    Ok(dmrd(&payload, sequence, if burst == 0 { 0x10 } else { burst }, params))
}

pub fn terminator(sequence: u8, params: &DmrFrameParams) -> Result<[u8; 55], String> {
    validate(params)?;
    let mut payload = [0u8; 33];
    apply_sync(&DATA_SYNC, &mut payload);
    encode_full_lc(&mut payload, 2, 0x99, params);
    Ok(dmrd(&payload, sequence, 0x22, params))
}

pub fn crc5(input: &[u8]) -> u8 {
    let sum: u32 = input.iter().map(|&b| b as u32).sum();
    (sum % 31) as u8
}

pub fn rs129_parity(input: &[u8]) -> [u8; 3] {
    let polynomial = [64u8, 56u8, 14u8];
    let mut parity = [0u8; 3];
    for &byte in input {
        let feedback = byte ^ parity[2];
        parity[2] = parity[1] ^ gf_multiply(polynomial[2], feedback);
        parity[1] = parity[0] ^ gf_multiply(polynomial[1], feedback);
        parity[0] = gf_multiply(polynomial[0], feedback);
    }
    parity
}

pub fn golay2087(input: &[u8]) -> [u8; 3] {
    if input.len() != 3 {
        return [0u8; 3];
    }
    let encoded = GOLAY_TABLE[input[0] as usize];
    [input[0], (encoded & 0xff) as u8, ((encoded >> 8) & 0xff) as u8]
}

pub fn bptc_encode(input: &[u8; 12]) -> [u8; 33] {
    let payload = to_bits(input);
    let mut matrix = [false; 196];
    let mut pos = 0usize;
    let ranges = [
        4..=11,
        16..=26,
        31..=41,
        46..=56,
        61..=71,
        76..=86,
        91..=101,
        106..=116,
        121..=131,
    ];
    for range in ranges {
        for idx in range {
            matrix[idx] = payload[pos];
            pos += 1;
        }
    }
    for row in 0..9 {
        let start = row * 15 + 1;
        let mut row_bits = [false; 15];
        row_bits.copy_from_slice(&matrix[start..start + 15]);
        encode_hamming_15113(&mut row_bits);
        matrix[start..start + 15].copy_from_slice(&row_bits);
    }
    for col in 0..15 {
        let mut col_bits = [false; 13];
        for row in 0..13 {
            col_bits[row] = matrix[col + 1 + row * 15];
        }
        encode_hamming_1393(&mut col_bits);
        for row in 0..13 {
            matrix[col + 1 + row * 15] = col_bits[row];
        }
    }
    let mut raw = [false; 196];
    for idx in 0..196 {
        raw[(idx * 181) % 196] = matrix[idx];
    }
    let mut output = [0u8; 33];
    for idx in 0..12 {
        output[idx] = from_bits(&raw, idx * 8);
    }
    let center = from_bits(&raw, 96);
    output[12] = center & 0xc0;
    output[20] = (center >> 4) & 0x03;
    for idx in 0..12 {
        output[idx + 21] = from_bits(&raw, 100 + idx * 8);
    }
    output
}

fn validate(params: &DmrFrameParams) -> Result<(), String> {
    if params.source_id > 0x00ff_ffff {
        return Err("Invalid source ID".into());
    }
    if params.destination_id > 0x00ff_ffff {
        return Err("Invalid destination ID".into());
    }
    if !(1..=2).contains(&params.slot) {
        return Err("Invalid slot".into());
    }
    if params.color_code > 15 {
        return Err("Invalid color code".into());
    }
    Ok(())
}

fn lc(params: &DmrFrameParams) -> [u8; 9] {
    [
        if params.is_group_call { 0 } else { 3 },
        0,
        0,
        ((params.destination_id >> 16) & 0xff) as u8,
        ((params.destination_id >> 8) & 0xff) as u8,
        (params.destination_id & 0xff) as u8,
        ((params.source_id >> 16) & 0xff) as u8,
        ((params.source_id >> 8) & 0xff) as u8,
        (params.source_id & 0xff) as u8,
    ]
}

fn encode_full_lc(payload: &mut [u8; 33], data_type: u8, crc_mask: u8, params: &DmrFrameParams) {
    let lc_bytes = lc(params);
    let parity = rs129_parity(&lc_bytes);
    let mut full_lc = [0u8; 12];
    full_lc[..9].copy_from_slice(&lc_bytes);
    full_lc[9] = parity[2] ^ crc_mask;
    full_lc[10] = parity[1] ^ crc_mask;
    full_lc[11] = parity[0] ^ crc_mask;
    apply_slot_type(payload, data_type, params.color_code);
    let encoded = bptc_encode(&full_lc);
    payload[0..12].copy_from_slice(&encoded[0..12]);
    payload[12] = (payload[12] & 0x3f) | (encoded[12] & 0xc0);
    payload[20] = (payload[20] & 0xfc) | (encoded[20] & 0x03);
    payload[21..33].copy_from_slice(&encoded[21..33]);
}

fn dmrd(payload: &[u8; 33], sequence: u8, control: u8, params: &DmrFrameParams) -> [u8; 55] {
    let mut frame = [0u8; 55];
    frame[..4].copy_from_slice(b"DMRD");
    frame[4] = sequence;
    write_u24(params.source_id, &mut frame, 5);
    write_u24(params.destination_id, &mut frame, 8);
    frame[11..15].copy_from_slice(&params.repeater_id.to_be_bytes());
    frame[15] = (if params.slot == 2 { 0x80 } else { 0 })
        | (if params.is_group_call { 0 } else { 0x40 })
        | control;
    frame[16..20].copy_from_slice(&params.stream_id.to_le_bytes());
    frame[20..53].copy_from_slice(payload);
    frame
}

fn apply_sync(sync: &[u8; 7], payload: &mut [u8; 33]) {
    for i in 0..7 {
        payload[i + 13] = (payload[i + 13] & !SYNC_MASK[i]) | sync[i];
    }
}

fn apply_slot_type(payload: &mut [u8; 33], data_type: u8, color_code: u8) {
    let encoded = golay2087(&[(color_code << 4) | data_type, 0, 0]);
    payload[12] = (payload[12] & 0xc0) | ((encoded[0] >> 2) & 0x3f);
    payload[13] = (payload[13] & 0x0f) | ((encoded[0] << 6) & 0xc0) | ((encoded[1] >> 2) & 0x30);
    payload[19] = (payload[19] & 0xf0) | ((encoded[1] >> 2) & 0x0f);
    payload[20] = (payload[20] & 0x03) | ((encoded[1] << 6) & 0xc0) | ((encoded[2] >> 2) & 0x3c);
}

fn embed_lc(payload: &mut [u8; 33], burst: u8, params: &DmrFrameParams) {
    let raw = embedded_lc_bits(params);
    let lcss: u8;
    if (1..=4).contains(&burst) {
        let chunk = (burst - 1) as usize;
        let mut signalling = [false; 40];
        signalling[4..36].copy_from_slice(&raw[chunk * 32..chunk * 32 + 32]);
        let b0 = from_bits(&signalling, 0);
        let b1 = from_bits(&signalling, 8);
        let b2 = from_bits(&signalling, 16);
        let b3 = from_bits(&signalling, 24);
        let b4 = from_bits(&signalling, 32);
        payload[14] = (payload[14] & 0xf0) | (b0 & 0x0f);
        payload[15] = b1;
        payload[16] = b2;
        payload[17] = b3;
        payload[18] = (payload[18] & 0xf0) | (b4 & 0xf0);
        lcss = if chunk == 0 {
            1
        } else if chunk == 3 {
            2
        } else {
            3
        };
    } else {
        payload[14] &= 0xf0;
        payload[15] = 0;
        payload[16] = 0;
        payload[17] = 0;
        payload[18] &= 0x0f;
        lcss = 0;
    }
    let emb = qr1676((params.color_code << 4) | ((lcss << 1) & 0x06));
    payload[13] = (payload[13] & 0xf0) | ((emb[0] >> 4) & 0x0f);
    payload[14] = (payload[14] & 0x0f) | ((emb[0] << 4) & 0xf0);
    payload[18] = (payload[18] & 0xf0) | ((emb[1] >> 4) & 0x0f);
    payload[19] = (payload[19] & 0x0f) | ((emb[1] << 4) & 0xf0);
}

fn embedded_lc_bits(params: &DmrFrameParams) -> [bool; 128] {
    let lc_bytes = lc(params);
    let payload = to_bits(&lc_bytes);
    let crc = crc5(&lc_bytes);
    let mut matrix = [false; 128];
    matrix[106] = (crc & 0x01) != 0;
    matrix[90] = (crc & 0x02) != 0;
    matrix[74] = (crc & 0x04) != 0;
    matrix[58] = (crc & 0x08) != 0;
    matrix[42] = (crc & 0x10) != 0;
    let mut pos = 0usize;
    let ranges = [
        0..11,
        16..27,
        32..42,
        48..58,
        64..74,
        80..90,
        96..106,
    ];
    for range in ranges {
        for idx in range {
            matrix[idx] = payload[pos];
            pos += 1;
        }
    }
    for row in 0..7 {
        let start = row * 16;
        let mut row_bits = [false; 16];
        row_bits.copy_from_slice(&matrix[start..start + 16]);
        encode_hamming_16114(&mut row_bits);
        matrix[start..start + 16].copy_from_slice(&row_bits);
    }
    for col in 0..16 {
        let mut parity = false;
        for row in 0..7 {
            parity ^= matrix[col + row * 16];
        }
        matrix[col + 112] = parity;
    }
    let mut raw = [false; 128];
    let mut source = 0usize;
    for slot in &mut raw {
        *slot = matrix[source];
        source += 16;
        if source > 127 {
            source -= 127;
        }
    }
    raw
}

fn encode_hamming_15113(bits: &mut [bool; 15]) {
    bits[11] = bits[0] ^ bits[1] ^ bits[2] ^ bits[3] ^ bits[5] ^ bits[7] ^ bits[8];
    bits[12] = bits[1] ^ bits[2] ^ bits[3] ^ bits[4] ^ bits[6] ^ bits[8] ^ bits[9];
    bits[13] = bits[2] ^ bits[3] ^ bits[4] ^ bits[5] ^ bits[7] ^ bits[9] ^ bits[10];
    bits[14] = bits[0] ^ bits[1] ^ bits[2] ^ bits[4] ^ bits[6] ^ bits[7] ^ bits[10];
}

fn encode_hamming_1393(bits: &mut [bool; 13]) {
    bits[9] = bits[0] ^ bits[1] ^ bits[3] ^ bits[5] ^ bits[6];
    bits[10] = bits[0] ^ bits[1] ^ bits[2] ^ bits[4] ^ bits[6] ^ bits[7];
    bits[11] = bits[0] ^ bits[1] ^ bits[2] ^ bits[3] ^ bits[5] ^ bits[7] ^ bits[8];
    bits[12] = bits[0] ^ bits[2] ^ bits[4] ^ bits[5] ^ bits[8];
}

fn encode_hamming_16114(bits: &mut [bool; 16]) {
    bits[11] = bits[0] ^ bits[1] ^ bits[2] ^ bits[3] ^ bits[5] ^ bits[7] ^ bits[8];
    bits[12] = bits[1] ^ bits[2] ^ bits[3] ^ bits[4] ^ bits[6] ^ bits[8] ^ bits[9];
    bits[13] = bits[2] ^ bits[3] ^ bits[4] ^ bits[5] ^ bits[7] ^ bits[9] ^ bits[10];
    bits[14] = bits[0] ^ bits[1] ^ bits[2] ^ bits[4] ^ bits[6] ^ bits[7] ^ bits[10];
    bits[15] = bits[0] ^ bits[2] ^ bits[5] ^ bits[6] ^ bits[8] ^ bits[9] ^ bits[10];
}

fn qr1676(value: u8) -> [u8; 2] {
    let encoded = QR_TABLE[((value >> 1) & 0x7f) as usize];
    [((encoded >> 8) & 0xff) as u8, (encoded & 0xff) as u8]
}

fn gf_multiply(left: u8, right: u8) -> u8 {
    let mut a = left;
    let mut b = right;
    let mut result = 0u8;
    while b != 0 {
        if (b & 1) != 0 {
            result ^= a;
        }
        let carry = (a & 0x80) != 0;
        a <<= 1;
        if carry {
            a ^= 0x1d;
        }
        b >>= 1;
    }
    result
}

fn to_bits(data: &[u8]) -> Vec<bool> {
    let mut out = Vec::with_capacity(data.len() * 8);
    for &b in data {
        for bit in 0..8 {
            out.push((b & (0x80 >> bit)) != 0);
        }
    }
    out
}

fn from_bits(bits: &[bool], offset: usize) -> u8 {
    let mut val = 0u8;
    for i in 0..8 {
        if bits[offset + i] {
            val |= 0x80 >> i;
        }
    }
    val
}

fn read_u24(data: &[u8], offset: usize) -> u32 {
    ((data[offset] as u32) << 16) | ((data[offset + 1] as u32) << 8) | (data[offset + 2] as u32)
}

fn write_u24(value: u32, out: &mut [u8], offset: usize) {
    out[offset] = ((value >> 16) & 0xff) as u8;
    out[offset + 1] = ((value >> 8) & 0xff) as u8;
    out[offset + 2] = (value & 0xff) as u8;
}

const GOLAY_TABLE: [u16; 256] = [
    0x0000,0xb08e,0xe093,0x501d,0x70a9,0xc027,0x903a,0x20b4,0x60dc,0xd052,0x804f,0x30c1,0x1075,0xa0fb,0xf0e6,0x4068,
    0x7036,0xc0b8,0x90a5,0x202b,0x009f,0xb011,0xe00c,0x5082,0x10ea,0xa064,0xf079,0x40f7,0x6043,0xd0cd,0x80d0,0x305e,
    0xd06c,0x60e2,0x30ff,0x8071,0xa0c5,0x104b,0x4056,0xf0d8,0xb0b0,0x003e,0x5023,0xe0ad,0xc019,0x7097,0x208a,0x9004,
    0xa05a,0x10d4,0x40c9,0xf047,0xd0f3,0x607d,0x3060,0x80ee,0xc086,0x7008,0x2015,0x909b,0xb02f,0x00a1,0x50bc,0xe032,
    0x90d9,0x2057,0x704a,0xc0c4,0xe070,0x50fe,0x00e3,0xb06d,0xf005,0x408b,0x1096,0xa018,0x80ac,0x3022,0x603f,0xd0b1,
    0xe0ef,0x5061,0x007c,0xb0f2,0x9046,0x20c8,0x70d5,0xc05b,0x8033,0x30bd,0x60a0,0xd02e,0xf09a,0x4014,0x1009,0xa087,
    0x40b5,0xf03b,0xa026,0x10a8,0x301c,0x8092,0xd08f,0x6001,0x2069,0x90e7,0xc0fa,0x7074,0x50c0,0xe04e,0xb053,0x00dd,
    0x3083,0x800d,0xd010,0x609e,0x402a,0xf0a4,0xa0b9,0x1037,0x505f,0xe0d1,0xb0cc,0x0042,0x20f6,0x9078,0xc065,0x70eb,
    0xa03d,0x10b3,0x40ae,0xf020,0xd094,0x601a,0x3007,0x8089,0xc0e1,0x706f,0x2072,0x90fc,0xb048,0x00c6,0x50db,0xe055,
    0xd00b,0x6085,0x3098,0x8016,0xa0a2,0x102c,0x4031,0xf0bf,0xb0d7,0x0059,0x5044,0xe0ca,0xc07e,0x70f0,0x20ed,0x9063,
    0x7051,0xc0df,0x90c2,0x204c,0x00f8,0xb076,0xe06b,0x50e5,0x108d,0xa003,0xf01e,0x4090,0x6024,0xd0aa,0x80b7,0x3039,
    0x0067,0xb0e9,0xe0f4,0x507a,0x70ce,0xc040,0x905d,0x20d3,0x60bb,0xd035,0x8028,0x30a6,0x1012,0xa09c,0xf081,0x400f,
    0x30e4,0x806a,0xd077,0x60f9,0x404d,0xf0c3,0xa0de,0x1050,0x5038,0xe0b6,0xb0ab,0x0025,0x2091,0x901f,0xc002,0x708c,
    0x40d2,0xf05c,0xa041,0x10cf,0x307b,0x80f5,0xd0e8,0x6066,0x200e,0x9080,0xc09d,0x7013,0x50a7,0xe029,0xb034,0x00ba,
    0xe088,0x5006,0x001b,0xb095,0x9021,0x20af,0x70b2,0xc03c,0x8054,0x30da,0x60c7,0xd049,0xf0fd,0x4073,0x106e,0xa0e0,
    0x90be,0x2030,0x702d,0xc0a3,0xe017,0x5099,0x0084,0xb00a,0xf062,0x40ec,0x10f1,0xa07f,0x80cb,0x3045,0x6058,0xd0d6,
];

const QR_TABLE: [u16; 128] = [
    0x0000,0x0273,0x04e5,0x0696,0x09c9,0x0bba,0x0d2c,0x0f5f,0x11e2,0x1391,0x1507,0x1774,0x182b,0x1a58,0x1cce,0x1ebd,
    0x21b7,0x23c4,0x2552,0x2721,0x287e,0x2a0d,0x2c9b,0x2ee8,0x3055,0x3226,0x34b0,0x36c3,0x399c,0x3bef,0x3d79,0x3f0a,
    0x411e,0x436d,0x45fb,0x4788,0x48d7,0x4aa4,0x4c32,0x4e41,0x50fc,0x528f,0x5419,0x566a,0x5935,0x5b46,0x5dd0,0x5fa3,
    0x60a9,0x62da,0x644c,0x663f,0x6960,0x6b13,0x6d85,0x6ff6,0x714b,0x7338,0x75ae,0x77dd,0x7882,0x7af1,0x7c67,0x7e14,
    0x804f,0x823c,0x84aa,0x86d9,0x8986,0x8bf5,0x8d63,0x8f10,0x91ad,0x93de,0x9548,0x973b,0x9864,0x9a17,0x9c81,0x9ef2,
    0xa1f8,0xa38b,0xa51d,0xa76e,0xa831,0xaa42,0xacd4,0xaea7,0xb01a,0xb269,0xb4ff,0xb68c,0xb9d3,0xbba0,0xbd36,0xbf45,
    0xc151,0xc322,0xc5b4,0xc7c7,0xc898,0xcaeb,0xcc7d,0xce0e,0xd0b3,0xd2c0,0xd456,0xd625,0xd97a,0xdb09,0xdd9f,0xdfec,
    0xe0e6,0xe295,0xe403,0xe670,0xe92f,0xeb5c,0xedca,0xefb9,0xf104,0xf377,0xf5e1,0xf792,0xf8cd,0xfabe,0xfc28,0xfe5b,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> DmrFrameParams {
        DmrFrameParams {
            source_id: 0x012345,
            destination_id: 0x6789ab,
            repeater_id: 0x11223344,
            stream_id: 0x01020304,
            slot: 2,
            color_code: 9,
            is_group_call: true,
        }
    }

    fn ambe_vec() -> [u8; 27] {
        let v = hex::decode("99caa0700550352a6ba8f8a2720754652a6bddc48253706559e3ef").unwrap();
        v.try_into().unwrap()
    }

    #[test]
    fn header_matches_droidstar_reference() {
        assert_eq!(
            hex::encode(voice_lc_header(&params()).unwrap()),
            "444d5244000123456789ab11223344a1040302010983283a423826189991f043a46d5d7f77fd757159f047384031abe30a8573833f0000"
        );
    }

    #[test]
    fn six_burst_superframe_matches_droidstar_reference() {
        let expected = [
            "444d5244010123456789ab11223344900403020199caa0700550352a6ba8f8a27207f7d5dd57dfd754652a6bddc48253706559e3ef0000",
            "444d5244020123456789ab11223344810403020199caa0700550352a6ba8f8a2720931b030927de754652a6bddc48253706559e3ef0000",
            "444d5244030123456789ab11223344820403020199caa0700550352a6ba8f8a272097390905333b754652a6bddc48253706559e3ef0000",
            "444d5244040123456789ab11223344830403020199caa0700550352a6ba8f8a2720973022283c3b754652a6bddc48253706559e3ef0000",
            "444d5244050123456789ab11223344840403020199caa0700550352a6ba8f8a2720950327362448754652a6bddc48253706559e3ef0000",
            "444d5244060123456789ab11223344850403020199caa0700550352a6ba8f8a27209100000000ad754652a6bddc48253706559e3ef0000",
        ];
        let p = params();
        let ambe = ambe_vec();
        for (burst, exp) in expected.iter().enumerate() {
            let frame = voice_burst(&ambe, burst as u8, (burst + 1) as u8, &p).unwrap();
            assert_eq!(hex::encode(frame), *exp, "burst {burst}");
            let parsed = DmrDFrame::parse(&frame).unwrap();
            let joined: Vec<u8> = parsed.ambe_frames.concat();
            assert_eq!(joined.as_slice(), ambe.as_slice());
            assert_eq!(parsed.stream_id, p.stream_id);
        }
    }

    #[test]
    fn terminator_and_fec_match_reference_vectors() {
        assert_eq!(
            hex::encode(terminator(7, &params()).unwrap()),
            "444d5244070123456789ab11223344a20403020109ec28ee4288266099e1f0e3a4ad5d7f77fd75760ce444004751a7a302856a830c0000"
        );
        assert_eq!(
            hex::encode(rs129_parity(&hex::decode("0000006789ab012345").unwrap())),
            "17b77d"
        );
        assert_eq!(
            hex::encode(golay2087(&hex::decode("910000").unwrap())),
            "918560"
        );
        assert_eq!(crc5(&hex::decode("0000006789ab012345").unwrap()), 0x14);
        let bptc_in: [u8; 12] = hex::decode("0000006789ab012345eb2181").unwrap().try_into().unwrap();
        assert_eq!(
            hex::encode(bptc_encode(&bptc_in)),
            "0983283a423826189991f043800000000000000001f047384031abe30a8573833f"
        );
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        let p = params();
        assert!(voice_burst(&ambe_vec(), 6, 1, &p).is_err());
        assert!(voice_lc_header(&DmrFrameParams { source_id: 0x0100_0000, ..p.clone() }).is_err());
        assert!(voice_lc_header(&DmrFrameParams { slot: 3, ..p.clone() }).is_err());
        assert!(voice_lc_header(&DmrFrameParams { color_code: 16, ..p }).is_err());
    }
}
