/*
 * Pure C99 wrapper around xombe AMBE+2/DMR vocoder for desktop Rust FFI.
 * MIT License
 */
#include "include/CDMR.h"

#include <stdlib.h>

#include "xombe/include/xombe.h"

struct CDMRVocoder {
    xombe_enc_mem enc_mem;
    xombe_dec_mem dec_mem;
    xombe_enc *encoder;
    xombe_dec *decoder;
};

CDMRVocoder *cdmr_vocoder_create(void) {
    CDMRVocoder *vocoder = (CDMRVocoder *)calloc(1, sizeof(CDMRVocoder));
    if (!vocoder) {
        return NULL;
    }
    vocoder->encoder = xombe_enc_init(&vocoder->enc_mem, NULL);
    vocoder->decoder = xombe_dec_init(&vocoder->dec_mem, XOMBE_DMR);
    if (!vocoder->encoder || !vocoder->decoder) {
        free(vocoder);
        return NULL;
    }
    return vocoder;
}

void cdmr_vocoder_destroy(CDMRVocoder *vocoder) {
    free(vocoder);
}

int cdmr_vocoder_encode(CDMRVocoder *vocoder, const int16_t *pcm, uint8_t *ambe) {
    int rc;
    if (!vocoder || !vocoder->encoder || !pcm || !ambe) {
        return -1;
    }
    rc = xombe_enc_frame(vocoder->encoder, pcm, NULL, ambe, NULL);
    return rc < 0 ? -1 : 0;
}

int cdmr_vocoder_decode(CDMRVocoder *vocoder, const uint8_t *ambe, int16_t *pcm) {
    int rc;
    if (!vocoder || !vocoder->decoder || !ambe || !pcm) {
        return -1;
    }
    rc = xombe_dec_frame(vocoder->decoder, ambe, 0, pcm);
    return rc < 0 ? -1 : 0;
}
