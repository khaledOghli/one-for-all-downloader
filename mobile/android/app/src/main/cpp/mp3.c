/* The door from Kotlin to LAME. Files are Kotlin's business; here only sound goes in and MP3 comes out. */
#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "lame.h"

typedef struct { lame_t lame; int channels; } Encoder;

#define JNI(type, name) JNIEXPORT type JNICALL Java_dev_oneforall_app_Lame_##name

/* kbps 0 asks for VBR of quality 2. Returns 0 when LAME cannot do it. */
JNI(jlong, open)(JNIEnv *env, jobject self, jint rate, jint channels, jint kbps) {
    Encoder *e = calloc(1, sizeof *e);
    if (!e) return 0;
    e->channels = channels == 1 ? 1 : 2;
    e->lame = lame_init();
    if (!e->lame) { free(e); return 0; }
    lame_set_in_samplerate(e->lame, rate);
    lame_set_num_channels(e->lame, e->channels);
    lame_set_mode(e->lame, e->channels == 1 ? MONO : JOINT_STEREO);
    if (kbps > 0) { lame_set_VBR(e->lame, vbr_off); lame_set_brate(e->lame, kbps); }
    else { lame_set_VBR(e->lame, vbr_mtrh); lame_set_VBR_q(e->lame, 2); }
    lame_set_bWriteVbrTag(e->lame, 1);
    /* The tags are written in Kotlin. */
    lame_set_write_id3tag_automatic(e->lame, 0);
    if (lame_init_params(e->lame) < 0) { lame_close(e->lame); free(e); return 0; }
    return (jlong)(intptr_t)e;
}

static float at(const uint8_t *p, int i, int is_float) {
    if (is_float) { float f; memcpy(&f, p + i * 4, 4); return f < -1 ? -1 : f > 1 ? 1 : f == f ? f : 0; }
    int16_t s;
    memcpy(&s, p + i * 2, 2);
    return s / 32768.0f;
}

/* Interleaved PCM of any number of channels. Returns how many bytes are in out, below 0 for an error. */
JNI(jint, encode)(JNIEnv *env, jobject self, jlong handle, jobject pcm, jint offset, jint frames, jint channels, jboolean is_float, jbyteArray out) {
    Encoder *e = (Encoder *)(intptr_t)handle;
    const uint8_t *base = (*env)->GetDirectBufferAddress(env, pcm);
    const jlong size = (*env)->GetDirectBufferCapacity(env, pcm);
    if (!e || !base || channels < 1 || frames < 1 || offset < 0 || offset + (jlong)frames * channels * (is_float ? 4 : 2) > size) return -10;
    const uint8_t *p = base + offset;
    float *left = malloc(sizeof(float) * 2 * (size_t)frames);
    if (!left) return -11;
    float *right = left + frames;
    for (int f = 0; f < frames; f++) {
        const int k = f * channels;
        float l = at(p, k, is_float), r = channels > 1 ? at(p, k + 1, is_float) : l;
        if (channels > 2) {
            /* Front left and right, centre, bass (left out), then pairs of left and right. */
            float gain = 1;
            for (int c = 2; c < channels; c++) {
                const float v = 0.7071f * at(p, k + c, is_float);
                const int centre = c == 2 && (channels == 3 || channels >= 5);
                if (c == 3 && channels >= 6) continue;
                const int pair = channels >= 6 || channels == 4 ? c : c - 1;
                if (centre) { l += v; r += v; } else if (pair % 2 == 0) l += v; else r += v;
                if (centre || pair % 2 == 0) gain += 0.7071f;
            }
            l /= gain;
            r /= gain;
        }
        left[f] = e->channels == 1 ? (l + r) / 2 : l;
        right[f] = r;
    }
    const jsize room = (*env)->GetArrayLength(env, out);
    jbyte *o = (*env)->GetByteArrayElements(env, out, NULL);
    const int n = o ? lame_encode_buffer_ieee_float(e->lame, left, right, frames, (unsigned char *)o, room) : -11;
    if (o) (*env)->ReleaseByteArrayElements(env, out, o, n > 0 ? 0 : JNI_ABORT);
    free(left);
    return n;
}

JNI(jint, flush)(JNIEnv *env, jobject self, jlong handle, jbyteArray out) {
    Encoder *e = (Encoder *)(intptr_t)handle;
    const jsize room = (*env)->GetArrayLength(env, out);
    jbyte *o = (*env)->GetByteArrayElements(env, out, NULL);
    const int n = o ? lame_encode_flush(e->lame, (unsigned char *)o, room) : -11;
    if (o) (*env)->ReleaseByteArrayElements(env, out, o, n > 0 ? 0 : JNI_ABORT);
    return n;
}

/* The first frame, which tells players how long the song is. Known only at the end. */
JNI(jint, tag)(JNIEnv *env, jobject self, jlong handle, jbyteArray out) {
    Encoder *e = (Encoder *)(intptr_t)handle;
    const jsize room = (*env)->GetArrayLength(env, out);
    jbyte *o = (*env)->GetByteArrayElements(env, out, NULL);
    const size_t n = o ? lame_get_lametag_frame(e->lame, (unsigned char *)o, room) : 0;
    if (o) (*env)->ReleaseByteArrayElements(env, out, o, n > 0 && n <= (size_t)room ? 0 : JNI_ABORT);
    return n <= (size_t)room ? (jint)n : 0;
}

JNI(void, close)(JNIEnv *env, jobject self, jlong handle) {
    Encoder *e = (Encoder *)(intptr_t)handle;
    if (!e) return;
    lame_close(e->lame);
    free(e);
}
