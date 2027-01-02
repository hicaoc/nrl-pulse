/*
 * Copyright (C) 2026 PTTApp contributors
 *
 * MIT License
 */
#ifndef CDMR_H
#define CDMR_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define CDMR_PCM_SAMPLE_COUNT 160
#define CDMR_AMBE_FRAME_BYTE_COUNT 9
#define CDMR_ENCODER_DELAY_FRAMES 3

typedef struct CDMRVocoder CDMRVocoder;

CDMRVocoder *cdmr_vocoder_create(void);
void cdmr_vocoder_destroy(CDMRVocoder *vocoder);

/* PCM is 160 native-endian signed 16-bit samples. AMBE output is 9 bytes (DMR rate-33 air frame).
 * The xombe DMR encoder has a three-frame look-ahead delay; its first three output frames are
 * standard DMR silence frames.
 */
int cdmr_vocoder_encode(CDMRVocoder *vocoder, const int16_t *pcm, uint8_t *ambe);
int cdmr_vocoder_decode(CDMRVocoder *vocoder, const uint8_t *ambe, int16_t *pcm);

#ifdef __cplusplus
}
#endif
#endif
