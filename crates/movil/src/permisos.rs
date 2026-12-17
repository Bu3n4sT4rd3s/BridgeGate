//! Permisos de Android que hay que pedir en marcha (el micrófono), por JNI a la actividad.
use jni::sys::{JNIEnv, JavaVM, jobject, jvalue, JNI_OK};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

static VM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ACT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static PEDIDO: AtomicBool = AtomicBool::new(false);

pub fn init(vm: *mut c_void, activity: *mut c_void) {
    VM.store(vm, Ordering::SeqCst);
    ACT.store(activity, Ordering::SeqCst);
}

/// Llama a `f` con el JNIEnv de este hilo (se engancha y se suelta si hace falta).
pub(crate) fn con_env<R>(f: impl FnOnce(*mut JNIEnv, jobject) -> R) -> Option<R> {
    let vm = VM.load(Ordering::SeqCst) as *mut JavaVM;
    let act = ACT.load(Ordering::SeqCst) as jobject;
    if vm.is_null() || act.is_null() {
        return None;
    }
    unsafe {
        let mut env: *mut c_void = std::ptr::null_mut();
        let get = (**vm).v1_4.GetEnv;
        let attached = get(vm, &mut env, jni::sys::JNI_VERSION_1_6) == JNI_OK;
        if !attached {
            let att = (**vm).v1_4.AttachCurrentThread;
            if att(vm, &mut env, std::ptr::null_mut()) != JNI_OK {
                return None;
            }
        }
        let r = f(env as *mut JNIEnv, act);
        if !attached {
            ((**vm).v1_4.DetachCurrentThread)(vm);
        }
        Some(r)
    }
}

pub(crate) unsafe fn limpiar(env: *mut JNIEnv) -> bool {
    unsafe {
        let e = &**env;
        if (e.v1_2.ExceptionCheck)(env) {
            (e.v1_1.ExceptionClear)(env);
            return true;
        }
        false
    }
}

/// ¿Hay permiso de micrófono? Si no, lo pide (una vez por arranque) y devuelve false.
pub fn microfono() -> bool {
    const P: &std::ffi::CStr = c"android.permission.RECORD_AUDIO";
    con_env(|env, act| unsafe {
        let e = &**env;
        let cls = (e.v1_1.GetObjectClass)(env, act);
        let check = (e.v1_1.GetMethodID)(env, cls, c"checkSelfPermission".as_ptr(), c"(Ljava/lang/String;)I".as_ptr());
        if check.is_null() || limpiar(env) {
            return false;
        }
        let s = (e.v1_1.NewStringUTF)(env, P.as_ptr());
        let args = [jvalue { l: s }];
        let r = (e.v1_1.CallIntMethodA)(env, act, check, args.as_ptr());
        if limpiar(env) {
            return false;
        }
        if r == 0 {
            return true;
        }
        if !PEDIDO.swap(true, Ordering::SeqCst) {
            let req = (e.v1_1.GetMethodID)(env, cls, c"requestPermissions".as_ptr(), c"([Ljava/lang/String;I)V".as_ptr());
            let scls = (e.v1_1.FindClass)(env, c"java/lang/String".as_ptr());
            if !req.is_null() && !scls.is_null() {
                let arr = (e.v1_1.NewObjectArray)(env, 1, scls, s);
                let a = [jvalue { l: arr }, jvalue { i: 1 }];
                (e.v1_1.CallVoidMethodA)(env, act, req, a.as_ptr());
                limpiar(env);
                tracing::info!("pidiendo permiso de micrófono");
            }
        }
        false
    })
    .unwrap_or(false)
}
