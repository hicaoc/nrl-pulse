use std::ffi::c_void;

pub const PCM_SAMPLE_COUNT: usize = 160;
pub const AMBE_FRAME_BYTES: usize = 9;
pub const ENCODER_DELAY_FRAMES: usize = 3;

extern "C" {
    fn cdmr_vocoder_create() -> *mut c_void;
    fn cdmr_vocoder_destroy(vocoder: *mut c_void);
    fn cdmr_vocoder_encode(vocoder: *mut c_void, pcm: *const i16, ambe: *mut u8) -> i32;
    fn cdmr_vocoder_decode(vocoder: *mut c_void, ambe: *const u8, pcm: *mut i16) -> i32;
}

pub struct DmrVocoder {
    ptr: *mut c_void,
}

// Each DmrVocoder wraps an independent xombe instance with no shared mutable globals.
unsafe impl Send for DmrVocoder {}

impl DmrVocoder {
    pub fn new() -> Result<Self, String> {
        let ptr = unsafe { cdmr_vocoder_create() };
        if ptr.is_null() {
            return Err("无法初始化 DMR AMBE+2 声码器".into());
        }
        Ok(Self { ptr })
    }

    pub fn encode(&mut self, pcm: &[i16; PCM_SAMPLE_COUNT]) -> Result<[u8; AMBE_FRAME_BYTES], String> {
        let mut out = [0u8; AMBE_FRAME_BYTES];
        let rc = unsafe { cdmr_vocoder_encode(self.ptr, pcm.as_ptr(), out.as_mut_ptr()) };
        if rc != 0 {
            return Err("DMR AMBE+2 编码失败".into());
        }
        Ok(out)
    }

    pub fn decode(&mut self, ambe: &[u8; AMBE_FRAME_BYTES]) -> Result<[i16; PCM_SAMPLE_COUNT], String> {
        let mut out = [0i16; PCM_SAMPLE_COUNT];
        let rc = unsafe { cdmr_vocoder_decode(self.ptr, ambe.as_ptr(), out.as_mut_ptr()) };
        if rc != 0 {
            return Err("DMR AMBE+2 解码失败".into());
        }
        Ok(out)
    }
}

impl Drop for DmrVocoder {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { cdmr_vocoder_destroy(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SILENCE_AMBE: [u8; 9] = [0xb9, 0xe8, 0x81, 0x52, 0x61, 0x73, 0x00, 0x2a, 0x6b];

    #[test]
    fn vocoder_roundtrip_sine_wave_and_silence() {
        let mut enc = DmrVocoder::new().expect("create encoder");
        let mut dec = DmrVocoder::new().expect("create decoder");

        // Decode standard DMR silence frame cleanly.
        let silence_pcm = dec.decode(&SILENCE_AMBE).expect("decode silence");
        assert_eq!(silence_pcm.len(), PCM_SAMPLE_COUNT);

        // Encode 16 frames (320ms) of 1 kHz sine wave; past 3-frame lookahead delay, output has energy.
        let mut max_energy = 0.0_f64;
        for f in 0..16 {
            let mut input = [0i16; PCM_SAMPLE_COUNT];
            for (i, sample) in input.iter_mut().enumerate() {
                let n = (f * PCM_SAMPLE_COUNT + i) as f64;
                *sample = (12_000.0 * (2.0 * std::f64::consts::PI * 1000.0 * n / 8000.0).sin()) as i16;
            }
            let ambe = enc.encode(&input).expect("encode frame");
            let pcm = dec.decode(&ambe).expect("decode frame");
            if f >= ENCODER_DELAY_FRAMES + 2 {
                let energy: f64 = pcm.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>()
                    / PCM_SAMPLE_COUNT as f64;
                if energy > max_energy {
                    max_energy = energy;
                }
            }
        }
        assert!(
            max_energy > 1_000.0,
            "expected non-zero reconstructed energy past encoder delay, got {max_energy}"
        );
    }
}
