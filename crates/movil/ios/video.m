// VideoToolbox para crates/movil/src/video_ios.rs: decodifica un fotograma y entrega sus tres planos.
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>
#import <VideoToolbox/VideoToolbox.h>

typedef struct {
    size_t w, h;
    const uint8_t *plano[3];
    size_t fila[3];
} Imagen;
typedef void (*Saca)(void *ctx, const Imagen *i);

typedef struct {
    CMVideoFormatDescriptionRef formato;
    VTDecompressionSessionRef sesion;
    // del fotograma en curso (la decodificación es síncrona)
    bool quiero;
    Saca saca;
    void *ctx;
    OSStatus estado;
} Dec;

static void salida(void *yo, void *f, OSStatus st, VTDecodeInfoFlags flags, CVImageBufferRef img, CMTime t, CMTime d) {
    Dec *x = yo;
    if (st != noErr) x->estado = st;
    if (st != noErr || !img || !x->quiero || !x->saca) return;
    if (CVPixelBufferLockBaseAddress(img, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) return;
    if (CVPixelBufferGetPlaneCount(img) == 3) {
        Imagen i = {.w = CVPixelBufferGetWidth(img), .h = CVPixelBufferGetHeight(img)};
        for (int k = 0; k < 3; k++) {
            i.plano[k] = CVPixelBufferGetBaseAddressOfPlane(img, k);
            i.fila[k] = CVPixelBufferGetBytesPerRowOfPlane(img, k);
        }
        x->saca(x->ctx, &i);
    }
    CVPixelBufferUnlockBaseAddress(img, kCVPixelBufferLock_ReadOnly);
}

bool pv_soporta_hevc(void) {
    return VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC);
}

void pv_soltar(void *p) {
    Dec *x = p;
    if (x->sesion) {
        VTDecompressionSessionInvalidate(x->sesion);
        CFRelease(x->sesion);
    }
    if (x->formato) CFRelease(x->formato);
    free(x);
}

void *pv_nuevo(bool hevc, const uint8_t *const *params, const size_t *largos, size_t n, int32_t *estado) {
    Dec *x = calloc(1, sizeof(Dec));
    OSStatus r = hevc ? CMVideoFormatDescriptionCreateFromHEVCParameterSets(NULL, n, params, largos, 4, NULL, &x->formato)
                      : CMVideoFormatDescriptionCreateFromH264ParameterSets(NULL, n, params, largos, 4, &x->formato);
    if (r == noErr) {
        NSDictionary *attrs = @{(id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_420YpCbCr8Planar)};
        VTDecompressionOutputCallbackRecord cb = {salida, x};
        r = VTDecompressionSessionCreate(NULL, x->formato, NULL, (__bridge CFDictionaryRef)attrs, &cb, &x->sesion);
    }
    *estado = r;
    if (r != noErr) {
        pv_soltar(x);
        return NULL;
    }
    VTSessionSetProperty(x->sesion, kVTDecompressionPropertyKey_RealTime, kCFBooleanTrue);
    return x;
}

int32_t pv_decodificar(void *p, const uint8_t *avcc, size_t n, bool quiero, Saca saca, void *ctx) {
    Dec *x = p;
    CMBlockBufferRef bloque = NULL;
    CMSampleBufferRef muestra = NULL;
    // (sin copiar: `avcc` vive hasta que esta función vuelve)
    OSStatus r = CMBlockBufferCreateWithMemoryBlock(NULL, (void *)avcc, n, kCFAllocatorNull, NULL, 0, n, 0, &bloque);
    if (r == noErr) r = CMSampleBufferCreateReady(NULL, bloque, x->formato, 1, 0, NULL, 1, &n, &muestra);
    if (r == noErr) {
        x->quiero = quiero;
        x->saca = saca;
        x->ctx = ctx;
        x->estado = noErr;
        r = VTDecompressionSessionDecodeFrame(x->sesion, muestra, quiero ? 0 : kVTDecodeFrame_DoNotOutputFrame, NULL, NULL);
        VTDecompressionSessionWaitForAsynchronousFrames(x->sesion);
        if (r == noErr) r = x->estado;
        x->saca = NULL;
        x->ctx = NULL;
    }
    if (muestra) CFRelease(muestra);
    if (bloque) CFRelease(bloque);
    return r;
}
