// Altavoz y micrófono (AudioUnit RemoteIO) para crates/movil/src/audio_ios.rs.
#import <AVFoundation/AVFoundation.h>
#import <AudioToolbox/AudioToolbox.h>

typedef void (*Altavoz)(void *ctx, int16_t *muestras, size_t fotogramas);
typedef void (*Micro)(void *ctx, const int16_t *muestras, size_t fotogramas);

#define MAX_FOTOGRAMAS 4096

typedef struct {
    AudioUnit au;
    Altavoz altavoz;
    Micro micro;
    void *ctx;
    bool menus;
    int16_t *buf; // (micrófono)
} Canal;

// Los canales abiertos: tras una interrupción (una llamada, Siri) hay que volver a arrancarlos.
static NSMutableArray<NSValue *> *abiertos;
static int micros, juegos; // (juegos: altavoces del juego o de la voz, no los de los menús)

static NSObject *cerrojo(void) {
    static NSObject *o;
    static dispatch_once_t una;
    dispatch_once(&una, ^{
        o = [NSObject new];
        abiertos = [NSMutableArray new];
        void (^volver)(NSNotification *) = ^(NSNotification *n) {
            NSNumber *tipo = n.userInfo[AVAudioSessionInterruptionTypeKey];
            if (tipo && tipo.unsignedIntegerValue != AVAudioSessionInterruptionTypeEnded) return;
            @synchronized(o) {
                if (!abiertos.count) return;
                [AVAudioSession.sharedInstance setActive:YES error:nil];
                for (NSValue *v in abiertos) AudioOutputUnitStart(((Canal *)v.pointerValue)->au);
            }
        };
        NSNotificationCenter *c = NSNotificationCenter.defaultCenter;
        [c addObserverForName:AVAudioSessionInterruptionNotification object:nil queue:nil usingBlock:volver];
        [c addObserverForName:@"UIApplicationDidBecomeActiveNotification" object:nil queue:nil usingBlock:volver];
    });
    return o;
}

// (con el cerrojo) Solo altavoz, o altavoz y micrófono.
static void sesion(void) {
    AVAudioSession *s = AVAudioSession.sharedInstance;
    NSError *e = nil;
    if (micros > 0) {
        [s setCategory:AVAudioSessionCategoryPlayAndRecord
                  mode:AVAudioSessionModeDefault
               options:AVAudioSessionCategoryOptionDefaultToSpeaker | AVAudioSessionCategoryOptionAllowBluetoothA2DP | AVAudioSessionCategoryOptionMixWithOthers
                 error:&e];
    } else if (juegos == 0) {
        // (solo los sonidos de los menús: callan con el interruptor de silencio)
        [s setCategory:AVAudioSessionCategoryAmbient error:&e];
    } else {
        [s setCategory:AVAudioSessionCategoryPlayback mode:AVAudioSessionModeDefault options:AVAudioSessionCategoryOptionMixWithOthers error:&e];
    }
    if (e) NSLog(@"audio: categoría: %@", e);
    [s setPreferredSampleRate:48000 error:nil];
    [s setPreferredIOBufferDuration:0.005 error:nil];
    e = nil;
    [s setActive:YES error:&e];
    if (e) NSLog(@"audio: sesión: %@", e);
}

static OSStatus reproducir(void *yo, AudioUnitRenderActionFlags *f, const AudioTimeStamp *t, UInt32 bus, UInt32 n, AudioBufferList *l) {
    Canal *c = yo;
    c->altavoz(c->ctx, l->mBuffers[0].mData, n);
    return noErr;
}

static OSStatus grabar(void *yo, AudioUnitRenderActionFlags *f, const AudioTimeStamp *t, UInt32 bus, UInt32 n, AudioBufferList *nada) {
    Canal *c = yo;
    if (n > MAX_FOTOGRAMAS) return noErr;
    AudioBufferList l = {1, {{1, n * 2, c->buf}}};
    OSStatus r = AudioUnitRender(c->au, f, t, 1, n, &l);
    if (r == noErr) c->micro(c->ctx, c->buf, n);
    return r;
}

static void soltar(Canal *c) {
    if (c->au) {
        AudioOutputUnitStop(c->au);
        AudioUnitUninitialize(c->au);
        AudioComponentInstanceDispose(c->au);
    }
    free(c->buf);
    free(c);
}

static void *abrir(Altavoz altavoz, Micro micro, void *ctx, bool menus) {
    @synchronized(cerrojo()) {
        if (micro) micros++;
        else if (!menus) juegos++;
        sesion();
        Canal *c = calloc(1, sizeof(Canal));
        c->altavoz = altavoz;
        c->micro = micro;
        c->ctx = ctx;
        c->menus = menus;
        AudioComponentDescription d = {kAudioUnitType_Output, kAudioUnitSubType_RemoteIO, kAudioUnitManufacturer_Apple, 0, 0};
        AudioComponent comp = AudioComponentFindNext(NULL, &d);
        OSStatus r = comp ? AudioComponentInstanceNew(comp, &c->au) : -1;
        UInt32 canales = micro ? 1 : 2, si = 1, no = 0;
        AudioStreamBasicDescription a = {
            .mSampleRate = 48000,
            .mFormatID = kAudioFormatLinearPCM,
            .mFormatFlags = kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
            .mBytesPerPacket = 2 * canales,
            .mFramesPerPacket = 1,
            .mBytesPerFrame = 2 * canales,
            .mChannelsPerFrame = canales,
            .mBitsPerChannel = 16,
        };
        if (r == noErr && micro) {
            c->buf = malloc(MAX_FOTOGRAMAS * 2);
            r = AudioUnitSetProperty(c->au, kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Input, 1, &si, sizeof si);
            if (r == noErr) r = AudioUnitSetProperty(c->au, kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Output, 0, &no, sizeof no);
            if (r == noErr) r = AudioUnitSetProperty(c->au, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 1, &a, sizeof a);
            AURenderCallbackStruct cb = {grabar, c};
            if (r == noErr) r = AudioUnitSetProperty(c->au, kAudioOutputUnitProperty_SetInputCallback, kAudioUnitScope_Global, 0, &cb, sizeof cb);
        } else if (r == noErr) {
            r = AudioUnitSetProperty(c->au, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &a, sizeof a);
            AURenderCallbackStruct cb = {reproducir, c};
            if (r == noErr) r = AudioUnitSetProperty(c->au, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &cb, sizeof cb);
        }
        if (r == noErr) r = AudioUnitInitialize(c->au);
        if (r == noErr) r = AudioOutputUnitStart(c->au);
        if (r != noErr) {
            NSLog(@"audio: no se pudo abrir (%d)", (int)r);
            soltar(c);
            if (micro) micros--;
            else if (!menus) juegos--;
            if (!menus) sesion();
            return NULL;
        }
        [abiertos addObject:[NSValue valueWithPointer:c]];
        // (al cambiar de categoría, iOS puede parar los que ya sonaban)
        for (NSValue *v in abiertos) AudioOutputUnitStart(((Canal *)v.pointerValue)->au);
        return c;
    }
}

void *pa_altavoz(Altavoz cb, void *ctx) {
    return abrir(cb, NULL, ctx, false);
}

// Los sonidos de los menús (crates/vita/cpal-shim).
void *pa_altavoz_menus(Altavoz cb, void *ctx) {
    return abrir(cb, NULL, ctx, true);
}

void *pa_micro(Micro cb, void *ctx) {
    return abrir(NULL, cb, ctx, false);
}

void pa_cerrar(void *h) {
    @synchronized(cerrojo()) {
        Canal *c = h;
        [abiertos removeObject:[NSValue valueWithPointer:c]];
        BOOL era_micro = c->micro != NULL, menus = c->menus;
        soltar(c);
        if (era_micro) micros--;
        else if (!menus) juegos--;
        if (!menus) sesion();
        if (!abiertos.count) {
            [AVAudioSession.sharedInstance setActive:NO withOptions:AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation error:nil];
        } else {
            for (NSValue *v in abiertos) AudioOutputUnitStart(((Canal *)v.pointerValue)->au);
        }
    }
}

bool pa_permiso_micro(void) {
    static dispatch_once_t una;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    AVAudioSession *s = AVAudioSession.sharedInstance;
    if (s.recordPermission == AVAudioSessionRecordPermissionGranted) return true;
    dispatch_once(&una, ^{
        dispatch_async(dispatch_get_main_queue(), ^{
            [s requestRecordPermission:^(BOOL si){}];
        });
    });
#pragma clang diagnostic pop
    return false;
}
