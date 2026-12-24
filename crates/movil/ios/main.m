// Bridge;Gate para iOS: ventana, OpenGL ES (EAGL), dedos, teclado y mandos. La app entera está en
// Rust (crates/movil/src/ios.rs); aquí solo va lo que pide UIKit.
#define GLES_SILENCE_DEPRECATION
#import <GameController/GameController.h>
#import <OpenGLES/ES3/gl.h>
#import <QuartzCore/QuartzCore.h>
#import <UIKit/UIKit.h>
#include "puente.h"

#define MAX_DEDOS 10

// --- La vista: superficie de OpenGL, dedos y teclado en pantalla ---

@interface Lienzo : UIView <UIKeyInput>
@property(nonatomic) UITextAutocorrectionType autocorrectionType;
@property(nonatomic) UITextAutocapitalizationType autocapitalizationType;
@property(nonatomic) UITextSpellCheckingType spellCheckingType;
@property(nonatomic) UITextSmartQuotesType smartQuotesType;
@property(nonatomic) UITextSmartDashesType smartDashesType;
@property(nonatomic) UIKeyboardAppearance keyboardAppearance;
@property(nonatomic) UIReturnKeyType returnKeyType;
- (void)pintar;
- (void)soltarDedos;
@end

@implementation Lienzo {
    EAGLContext *_gl;
    GLuint _fbo, _color;
    GLint _w, _h;
    BOOL _medir;
    __unsafe_unretained UITouch *_dedos[MAX_DEDOS];
}

+ (Class)layerClass {
    return [CAEAGLLayer class];
}

- (instancetype)initWithFrame:(CGRect)r {
    if ((self = [super initWithFrame:r])) {
        CAEAGLLayer *capa = (CAEAGLLayer *)self.layer;
        capa.opaque = YES;
        capa.drawableProperties = @{kEAGLDrawablePropertyRetainedBacking : @NO, kEAGLDrawablePropertyColorFormat : kEAGLColorFormatRGBA8};
        self.contentScaleFactor = UIScreen.mainScreen.nativeScale;
        self.multipleTouchEnabled = YES;
        self.autocorrectionType = UITextAutocorrectionTypeNo;
        self.autocapitalizationType = UITextAutocapitalizationTypeNone;
        self.spellCheckingType = UITextSpellCheckingTypeNo;
        self.smartQuotesType = UITextSmartQuotesTypeNo;
        self.smartDashesType = UITextSmartDashesTypeNo;
        self.keyboardAppearance = UIKeyboardAppearanceDark;
        self.returnKeyType = UIReturnKeyDone;
        _gl = [[EAGLContext alloc] initWithAPI:kEAGLRenderingAPIOpenGLES3];
        if (!_gl) puente_registro("sin OpenGL ES 3");
        _medir = YES;
    }
    return self;
}

- (void)layoutSubviews {
    [super layoutSubviews];
    _medir = YES;
}

- (void)superficie {
    _medir = NO;
    if (!_fbo) {
        glGenFramebuffers(1, &_fbo);
        glGenRenderbuffers(1, &_color);
    }
    glBindFramebuffer(GL_FRAMEBUFFER, _fbo);
    glBindRenderbuffer(GL_RENDERBUFFER, _color);
    [_gl renderbufferStorage:GL_RENDERBUFFER fromDrawable:(CAEAGLLayer *)self.layer];
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, _color);
    glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_WIDTH, &_w);
    glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_HEIGHT, &_h);
    if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) {
        puente_registro("superficie de OpenGL incompleta");
        _w = _h = 0;
    }
}

- (void)pintar {
    if (!_gl || self.bounds.size.width < 1 || self.bounds.size.height < 1) return;
    [EAGLContext setCurrentContext:_gl];
    if (_medir) [self superficie];
    glBindFramebuffer(GL_FRAMEBUFFER, _fbo);
    if (puente_fotograma((uint32_t)_w, (uint32_t)_h)) {
        glBindRenderbuffer(GL_RENDERBUFFER, _color);
        [_gl presentRenderbuffer:GL_RENDERBUFFER];
    }
}

// Dedos

- (void)dedos:(NSSet<UITouch *> *)ts fase:(int)fase {
    CGFloat k = self.contentScaleFactor;
    for (UITouch *t in ts) {
        int id = -1;
        for (int i = 0; i < MAX_DEDOS; i++)
            if (_dedos[i] == t) id = i;
        if (id < 0 && fase == 0)
            for (int i = 0; i < MAX_DEDOS && id < 0; i++)
                if (!_dedos[i]) {
                    _dedos[i] = t;
                    id = i;
                }
        if (id < 0) continue;
        CGPoint p = [t locationInView:self];
        puente_toque(fase, id, p.x * k, p.y * k);
        if (fase >= 2) _dedos[id] = nil;
    }
}
- (void)touchesBegan:(NSSet<UITouch *> *)ts withEvent:(UIEvent *)e {
    [self dedos:ts fase:0];
}
- (void)touchesMoved:(NSSet<UITouch *> *)ts withEvent:(UIEvent *)e {
    [self dedos:ts fase:1];
}
- (void)touchesEnded:(NSSet<UITouch *> *)ts withEvent:(UIEvent *)e {
    [self dedos:ts fase:2];
}
- (void)touchesCancelled:(NSSet<UITouch *> *)ts withEvent:(UIEvent *)e {
    [self dedos:ts fase:3];
}
- (void)soltarDedos {
    for (int i = 0; i < MAX_DEDOS; i++)
        if (_dedos[i]) {
            puente_toque(3, i, 0, 0);
            _dedos[i] = nil;
        }
}

// Teclado en pantalla

- (BOOL)canBecomeFirstResponder {
    return YES;
}
- (BOOL)hasText {
    return YES;
}
- (void)insertText:(NSString *)t {
    puente_texto(t.UTF8String);
}
- (void)deleteBackward {
    puente_texto("\b");
}
@end

// --- La pantalla ---

@interface Pantalla : UIViewController
- (void)pausa:(BOOL)si;
@end

@implementation Pantalla {
    Lienzo *_lienzo;
    CADisplayLink *_reloj;
    UIScreenEdgePanGestureRecognizer *_borde;
    CGFloat _alto_teclado;
    BOOL _jugando;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.blackColor;
    _lienzo = [[Lienzo alloc] initWithFrame:self.view.bounds];
    [self.view addSubview:_lienzo];
    // deslizar desde el borde izquierdo = atrás (iOS no tiene botón)
    _borde = [[UIScreenEdgePanGestureRecognizer alloc] initWithTarget:self action:@selector(atras:)];
    _borde.edges = UIRectEdgeLeft;
    [self.view addGestureRecognizer:_borde];
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(teclado:) name:UIKeyboardWillChangeFrameNotification object:nil];
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(sinTeclado:) name:UIKeyboardWillHideNotification object:nil];
    _reloj = [CADisplayLink displayLinkWithTarget:self selector:@selector(fotograma:)];
    _reloj.preferredFrameRateRange = CAFrameRateRangeMake(30, 60, 60);
    [_reloj addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    [self colocar];
}

// Dentro de la zona segura a los lados (la muesca) y, con el teclado abierto, subido lo justo para
// que se vea el campo que se escribe.
- (void)colocar {
    UIEdgeInsets s = self.view.safeAreaInsets;
    CGRect b = self.view.bounds;
    CGFloat sube = 0;
    float campo = puente_campo();
    if (_alto_teclado > 0 && campo >= 0) sube = MIN(MAX(campo * b.size.height + 16 - (b.size.height - _alto_teclado), 0), _alto_teclado);
    CGRect r = CGRectMake(s.left, -sube, b.size.width - s.left - s.right, b.size.height);
    if (!CGRectEqualToRect(r, _lienzo.frame)) _lienzo.frame = r;
}

- (void)fotograma:(CADisplayLink *)l {
    [self mando];
    [_lienzo pintar];
    BOOL quiere = puente_quiere_teclado();
    if (quiere != _lienzo.isFirstResponder) {
        if (quiere) {
            [_lienzo becomeFirstResponder];
        } else {
            [_lienzo resignFirstResponder];
            [self becomeFirstResponder];
        }
    }
    if (_alto_teclado > 0) [self colocar];
    BOOL jugando = puente_jugando();
    if (jugando != _jugando) {
        _jugando = jugando;
        UIApplication.sharedApplication.idleTimerDisabled = jugando;
        _borde.enabled = !jugando;
        [self setNeedsUpdateOfScreenEdgesDeferringSystemGestures];
    }
}

- (void)mando {
    GCExtendedGamepad *g = nil;
    for (GCController *c in GCController.controllers)
        if (c.extendedGamepad) {
            g = c.extendedGamepad;
            break;
        }
    float e[6] = {0};
    uint16_t b = 0;
    BOOL central = NO;
    if (g) {
        // (la máscara de botones de XInput)
        if (g.dpad.up.pressed) b |= 0x0001;
        if (g.dpad.down.pressed) b |= 0x0002;
        if (g.dpad.left.pressed) b |= 0x0004;
        if (g.dpad.right.pressed) b |= 0x0008;
        if (g.buttonMenu.pressed) b |= 0x0010;
        if (g.buttonOptions.pressed) b |= 0x0020;
        if (g.leftThumbstickButton.pressed) b |= 0x0040;
        if (g.rightThumbstickButton.pressed) b |= 0x0080;
        if (g.leftShoulder.pressed) b |= 0x0100;
        if (g.rightShoulder.pressed) b |= 0x0200;
        if (g.buttonA.pressed) b |= 0x1000;
        if (g.buttonB.pressed) b |= 0x2000;
        if (g.buttonX.pressed) b |= 0x4000;
        if (g.buttonY.pressed) b |= 0x8000;
        central = g.buttonHome.pressed;
        e[0] = g.leftThumbstick.xAxis.value;
        e[1] = -g.leftThumbstick.yAxis.value;
        e[2] = g.rightThumbstick.xAxis.value;
        e[3] = -g.rightThumbstick.yAxis.value;
        e[4] = g.leftTrigger.value;
        e[5] = g.rightTrigger.value;
    }
    puente_mando(g != nil, b, central, e);
}

- (void)atras:(UIGestureRecognizer *)g {
    if (g.state == UIGestureRecognizerStateBegan) puente_atras();
}

- (void)teclado:(NSNotification *)n {
    CGRect k = [self.view convertRect:[n.userInfo[UIKeyboardFrameEndUserInfoKey] CGRectValue] fromView:nil];
    _alto_teclado = MAX(self.view.bounds.size.height - k.origin.y, 0);
    [self colocar];
}
- (void)sinTeclado:(NSNotification *)n {
    _alto_teclado = 0;
    [self colocar];
}

- (void)pausa:(BOOL)si {
    if (si) {
        [_lienzo soltarDedos];
        glFinish(); // (en segundo plano, OpenGL no puede quedarse nada a medias: iOS cerraría la app)
    }
    _reloj.paused = si;
}

// Teclado físico

- (BOOL)canBecomeFirstResponder {
    return YES;
}

static const char *tecla(UIKey *k) {
    switch (k.keyCode) {
        case UIKeyboardHIDUsageKeyboardUpArrow: return "ArrowUp";
        case UIKeyboardHIDUsageKeyboardDownArrow: return "ArrowDown";
        case UIKeyboardHIDUsageKeyboardLeftArrow: return "ArrowLeft";
        case UIKeyboardHIDUsageKeyboardRightArrow: return "ArrowRight";
        case UIKeyboardHIDUsageKeyboardEscape: return "Escape";
        case UIKeyboardHIDUsageKeyboardTab: return "Tab";
        default: return NULL;
    }
}

- (BOOL)teclas:(NSSet<UIPress *> *)ps pulsadas:(BOOL)si {
    BOOL mia = NO;
    BOOL escribiendo = _lienzo.isFirstResponder;
    for (UIPress *p in ps) {
        if (!p.key) continue;
        const char *n = tecla(p.key);
        if (n) {
            puente_tecla(n, si, true);
            mia = YES;
        } else if (!escribiendo) {
            // (escribiendo, las letras, Intro y borrar llegan por insertText / deleteBackward)
            UIKeyboardHIDUsage c = p.key.keyCode;
            if (c == UIKeyboardHIDUsageKeyboardReturnOrEnter || c == UIKeyboardHIDUsageKeypadEnter) {
                puente_tecla("Enter", si, true);
            } else {
                puente_tecla(p.key.charactersIgnoringModifiers.uppercaseString.UTF8String, si, true);
            }
            mia = YES;
        }
    }
    return mia;
}
- (void)pressesBegan:(NSSet<UIPress *> *)ps withEvent:(UIPressesEvent *)e {
    if (![self teclas:ps pulsadas:YES]) [super pressesBegan:ps withEvent:e];
}
- (void)pressesEnded:(NSSet<UIPress *> *)ps withEvent:(UIPressesEvent *)e {
    if (![self teclas:ps pulsadas:NO]) [super pressesEnded:ps withEvent:e];
}
- (void)pressesCancelled:(NSSet<UIPress *> *)ps withEvent:(UIPressesEvent *)e {
    if (![self teclas:ps pulsadas:NO]) [super pressesCancelled:ps withEvent:e];
}

- (UIInterfaceOrientationMask)supportedInterfaceOrientations {
    return UIInterfaceOrientationMaskLandscape;
}
- (BOOL)prefersStatusBarHidden {
    return YES;
}
- (BOOL)prefersHomeIndicatorAutoHidden {
    return !_jugando;
}
// (jugando, el primer gesto desde un borde es del juego; hace falta repetirlo para salir)
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures {
    return _jugando ? UIRectEdgeAll : UIRectEdgeNone;
}
@end

// --- Arranque ---

@interface Escena : UIResponder <UIWindowSceneDelegate>
@property(strong, nonatomic) UIWindow *window;
@end

@implementation Escena
- (void)scene:(UIScene *)s willConnectToSession:(UISceneSession *)ss options:(UISceneConnectionOptions *)o {
    if (![s isKindOfClass:UIWindowScene.class]) return;
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)s];
    self.window.rootViewController = [Pantalla new];
    [self.window makeKeyAndVisible];
}
- (void)sceneDidEnterBackground:(UIScene *)s {
    [(Pantalla *)self.window.rootViewController pausa:YES];
}
- (void)sceneWillEnterForeground:(UIScene *)s {
    [(Pantalla *)self.window.rootViewController pausa:NO];
}
@end

@interface App : UIResponder <UIApplicationDelegate>
@end

@implementation App
- (BOOL)application:(UIApplication *)a didFinishLaunchingWithOptions:(NSDictionary *)o {
    NSFileManager *fm = NSFileManager.defaultManager;
    // la cuenta y las claves, en Application Support y fuera de las copias de iCloud
    NSURL *dir = [[fm URLsForDirectory:NSApplicationSupportDirectory inDomains:NSUserDomainMask].firstObject URLByAppendingPathComponent:@"puente" isDirectory:YES];
    [fm createDirectoryAtURL:dir withIntermediateDirectories:YES attributes:nil error:nil];
    [dir setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];
    // el registro, en Documentos: se ve en la app Archivos
    NSURL *docs = [fm URLsForDirectory:NSDocumentDirectory inDomains:NSUserDomainMask].firstObject;
    UIDevice *d = UIDevice.currentDevice;
    puente_inicio(dir.fileSystemRepresentation, [docs URLByAppendingPathComponent:@"puente.log"].fileSystemRepresentation, d.model.UTF8String, [NSString stringWithFormat:@"%@ %@", d.systemName, d.systemVersion].UTF8String);
    return YES;
}
- (UISceneConfiguration *)application:(UIApplication *)a configurationForConnectingSceneSession:(UISceneSession *)s options:(UISceneConnectionOptions *)o {
    UISceneConfiguration *c = [[UISceneConfiguration alloc] initWithName:nil sessionRole:s.role];
    c.delegateClass = Escena.class;
    return c;
}
@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(App.class));
    }
}
