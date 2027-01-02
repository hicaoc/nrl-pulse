# xombe AMBE+2 (DMR half-rate)

The files in `xombe/` were imported from xombe:

- Upstream: https://github.com/x0rro/xombe
- Version / revision: `v0.1.0` (`2f0a8e744645b51c1749a39c8a4ee581fef1f20a`)
- Component: C99 AMBE+2 half-rate (2450 bit/s voice, DMR 3600x2450 rate-33 air frames) encoder, decoder, and channel FEC (built with `XOMBE_HAVE_ENCODER=1`, `XOMBE_HAVE_DSTAR=0`, `XOMBE_KERNELS_Q15=0`)
- License: MIT License (`LICENSE_MIT.txt`)

`CDMR.cpp` and `include/CDMR.h` provide the thin C bridge used by Android JNI and iOS SwiftPM.

## DMR framing and FEC

`DmrFrameCodec` (Android) / `DMRFrameCodec.swift` (iOS) implements DMR framing, BPTC (196,96), Hamming, Golay (20,8,7), Reed-Solomon (12,9), CRC-5, AudioSync, and Embedded LC algorithms originally ported from DroidStar (`978cf0bd3e007806d9ab340f11201294ce805053`).
