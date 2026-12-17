//! Instalar una versión nueva (actualizar.rs, ya descargada y comprobada): el APK se guarda en
//! Descargas (MediaStore, Android 10+) y se abre el instalador del sistema, que pide confirmar.
//! Sin código Java (la app es una NativeActivity): todo por JNI. En Android 9 no hay MediaStore
//! de descargas: se abre la descarga de GitHub en el navegador.
use crate::permisos::{con_env, limpiar};
use anyhow::{Context, Result, bail};
use jni::sys::{JNIEnv, jobject, jvalue};
use std::ffi::CStr;

const MIME: &CStr = c"application/vnd.android.package-archive";
const GITHUB: &CStr = c"https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest/download/BridgeGate-Android-beta.apk";

/// Dónde se apunta el APK guardado en Descargas (para borrarlo en el próximo arranque).
fn marca() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("PUENTE_DIR").unwrap_or_else(|| ".".into())).join("apk-en-descargas.txt")
}

pub fn apk(path: &std::path::Path) -> Result<()> {
    let datos = std::fs::read(path)?;
    let nombre = path.file_name().and_then(|n| n.to_str()).unwrap_or("BridgeGate.apk").to_string();
    con_env(|env, act| unsafe { instalar(env, act, &nombre, &datos) }).context("sin acceso a Android (JNI)")?
}

/// Borra de Descargas el APK de la actualización anterior (ya instalada).
pub fn limpiar_descargas() {
    let Ok(uri) = std::fs::read_to_string(marca()) else { return };
    let _ = std::fs::remove_file(marca());
    let uri = std::ffi::CString::new(uri.trim()).unwrap_or_default();
    let _ = con_env(|env, act| unsafe {
        let e = &**env;
        let Some(cr) = llamar_obj(env, act, c"getContentResolver", c"()Landroid/content/ContentResolver;", &[]) else { return };
        let uri_cls = (e.v1_1.FindClass)(env, c"android/net/Uri".as_ptr());
        let parse = (e.v1_1.GetStaticMethodID)(env, uri_cls, c"parse".as_ptr(), c"(Ljava/lang/String;)Landroid/net/Uri;".as_ptr());
        if parse.is_null() || limpiar(env) {
            return;
        }
        let s = (e.v1_1.NewStringUTF)(env, uri.as_ptr());
        let u = (e.v1_1.CallStaticObjectMethodA)(env, uri_cls, parse, [jvalue { l: s }].as_ptr());
        if u.is_null() || limpiar(env) {
            return;
        }
        let nulo = std::ptr::null_mut();
        let n = llamar_int(env, cr, c"delete", c"(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I", &[jvalue { l: u }, jvalue { l: nulo }, jvalue { l: nulo }]);
        tracing::info!("actualizaciones: APK anterior borrado de Descargas ({n:?})");
    });
}

unsafe fn sdk(env: *mut JNIEnv) -> i32 {
    unsafe {
        let e = &**env;
        let cls = (e.v1_1.FindClass)(env, c"android/os/Build$VERSION".as_ptr());
        let f = (e.v1_1.GetStaticFieldID)(env, cls, c"SDK_INT".as_ptr(), c"I".as_ptr());
        if f.is_null() || limpiar(env) {
            return 0;
        }
        (e.v1_1.GetStaticIntField)(env, cls, f)
    }
}

unsafe fn llamar_obj(env: *mut JNIEnv, obj: jobject, m: &CStr, sig: &CStr, args: &[jvalue]) -> Option<jobject> {
    unsafe {
        let e = &**env;
        let cls = (e.v1_1.GetObjectClass)(env, obj);
        let id = (e.v1_1.GetMethodID)(env, cls, m.as_ptr(), sig.as_ptr());
        if id.is_null() || limpiar(env) {
            return None;
        }
        let r = (e.v1_1.CallObjectMethodA)(env, obj, id, args.as_ptr());
        if limpiar(env) { None } else { Some(r) }
    }
}

unsafe fn llamar_int(env: *mut JNIEnv, obj: jobject, m: &CStr, sig: &CStr, args: &[jvalue]) -> Option<i32> {
    unsafe {
        let e = &**env;
        let cls = (e.v1_1.GetObjectClass)(env, obj);
        let id = (e.v1_1.GetMethodID)(env, cls, m.as_ptr(), sig.as_ptr());
        if id.is_null() || limpiar(env) {
            return None;
        }
        let r = (e.v1_1.CallIntMethodA)(env, obj, id, args.as_ptr());
        if limpiar(env) { None } else { Some(r) }
    }
}

/// `new Intent(accion)` con datos y tipo, y abrirlo.
unsafe fn abrir(env: *mut JNIEnv, act: jobject, accion: &CStr, uri: jobject, tipo: Option<&CStr>, flags: i32) -> Result<()> {
    unsafe {
        let e = &**env;
        let cls = (e.v1_1.FindClass)(env, c"android/content/Intent".as_ptr());
        let ctor = (e.v1_1.GetMethodID)(env, cls, c"<init>".as_ptr(), c"(Ljava/lang/String;)V".as_ptr());
        if ctor.is_null() || limpiar(env) {
            bail!("Intent");
        }
        let a = (e.v1_1.NewStringUTF)(env, accion.as_ptr());
        let it = (e.v1_1.NewObjectA)(env, cls, ctor, [jvalue { l: a }].as_ptr());
        if it.is_null() || limpiar(env) {
            bail!("Intent");
        }
        match tipo {
            Some(t) => {
                let t = (e.v1_1.NewStringUTF)(env, t.as_ptr());
                llamar_obj(env, it, c"setDataAndType", c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;", &[jvalue { l: uri }, jvalue { l: t }]).context("setDataAndType")?;
            }
            None => {
                llamar_obj(env, it, c"setData", c"(Landroid/net/Uri;)Landroid/content/Intent;", &[jvalue { l: uri }]).context("setData")?;
            }
        }
        llamar_obj(env, it, c"addFlags", c"(I)Landroid/content/Intent;", &[jvalue { i: flags }]).context("addFlags")?;
        let acls = (e.v1_1.GetObjectClass)(env, act);
        let start = (e.v1_1.GetMethodID)(env, acls, c"startActivity".as_ptr(), c"(Landroid/content/Intent;)V".as_ptr());
        if start.is_null() || limpiar(env) {
            bail!("startActivity");
        }
        (e.v1_1.CallVoidMethodA)(env, act, start, [jvalue { l: it }].as_ptr());
        if limpiar(env) {
            bail!("no se pudo abrir {}", accion.to_string_lossy());
        }
        Ok(())
    }
}

/// `ContentValues` con pares texto y número.
unsafe fn valores(env: *mut JNIEnv, textos: &[(&CStr, &str)], numeros: &[(&CStr, i32)]) -> Result<jobject> {
    unsafe {
        let e = &**env;
        let cls = (e.v1_1.FindClass)(env, c"android/content/ContentValues".as_ptr());
        let ctor = (e.v1_1.GetMethodID)(env, cls, c"<init>".as_ptr(), c"()V".as_ptr());
        let cv = (e.v1_1.NewObjectA)(env, cls, ctor, std::ptr::null());
        if cv.is_null() || limpiar(env) {
            bail!("ContentValues");
        }
        let put_s = (e.v1_1.GetMethodID)(env, cls, c"put".as_ptr(), c"(Ljava/lang/String;Ljava/lang/String;)V".as_ptr());
        let put_i = (e.v1_1.GetMethodID)(env, cls, c"put".as_ptr(), c"(Ljava/lang/String;Ljava/lang/Integer;)V".as_ptr());
        let icls = (e.v1_1.FindClass)(env, c"java/lang/Integer".as_ptr());
        let value_of = (e.v1_1.GetStaticMethodID)(env, icls, c"valueOf".as_ptr(), c"(I)Ljava/lang/Integer;".as_ptr());
        if put_s.is_null() || put_i.is_null() || value_of.is_null() || limpiar(env) {
            bail!("ContentValues.put");
        }
        for (k, v) in textos {
            let v = std::ffi::CString::new(*v)?;
            let a = [jvalue { l: (e.v1_1.NewStringUTF)(env, k.as_ptr()) }, jvalue { l: (e.v1_1.NewStringUTF)(env, v.as_ptr()) }];
            (e.v1_1.CallVoidMethodA)(env, cv, put_s, a.as_ptr());
        }
        for (k, v) in numeros {
            let n = (e.v1_1.CallStaticObjectMethodA)(env, icls, value_of, [jvalue { i: *v }].as_ptr());
            let a = [jvalue { l: (e.v1_1.NewStringUTF)(env, k.as_ptr()) }, jvalue { l: n }];
            (e.v1_1.CallVoidMethodA)(env, cv, put_i, a.as_ptr());
        }
        if limpiar(env) {
            bail!("ContentValues.put");
        }
        Ok(cv)
    }
}

unsafe fn instalar(env: *mut JNIEnv, act: jobject, nombre: &str, datos: &[u8]) -> Result<()> {
    unsafe {
        let e = &**env;
        // FLAG_GRANT_READ_URI_PERMISSION | FLAG_ACTIVITY_NEW_TASK
        let flags = 0x0000_0001 | 0x1000_0000;
        if sdk(env) < 29 {
            // Android 9: la descarga de GitHub en el navegador (al abrirla, se instala)
            let uri_cls = (e.v1_1.FindClass)(env, c"android/net/Uri".as_ptr());
            let parse = (e.v1_1.GetStaticMethodID)(env, uri_cls, c"parse".as_ptr(), c"(Ljava/lang/String;)Landroid/net/Uri;".as_ptr());
            let s = (e.v1_1.NewStringUTF)(env, GITHUB.as_ptr());
            let u = (e.v1_1.CallStaticObjectMethodA)(env, uri_cls, parse, [jvalue { l: s }].as_ptr());
            if u.is_null() || limpiar(env) {
                bail!("Uri.parse");
            }
            return abrir(env, act, c"android.intent.action.VIEW", u, None, 0x1000_0000);
        }
        let cr = llamar_obj(env, act, c"getContentResolver", c"()Landroid/content/ContentResolver;", &[]).context("getContentResolver")?;
        let dl = (e.v1_1.FindClass)(env, c"android/provider/MediaStore$Downloads".as_ptr());
        let f = (e.v1_1.GetStaticFieldID)(env, dl, c"EXTERNAL_CONTENT_URI".as_ptr(), c"Landroid/net/Uri;".as_ptr());
        if f.is_null() || limpiar(env) {
            bail!("MediaStore.Downloads");
        }
        let coleccion = (e.v1_1.GetStaticObjectField)(env, dl, f);
        let mime = MIME.to_str()?;
        let cv = valores(env, &[(c"_display_name", nombre), (c"mime_type", mime)], &[(c"is_pending", 1)])?;
        let uri = llamar_obj(env, cr, c"insert", c"(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;", &[jvalue { l: coleccion }, jvalue { l: cv }]).filter(|u| !u.is_null()).context("no se pudo guardar en Descargas")?;
        // escribir el APK por el descriptor que da Android
        let modo = (e.v1_1.NewStringUTF)(env, c"w".as_ptr());
        let pfd = llamar_obj(env, cr, c"openFileDescriptor", c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;", &[jvalue { l: uri }, jvalue { l: modo }]).filter(|p| !p.is_null()).context("openFileDescriptor")?;
        let fd = llamar_int(env, pfd, c"detachFd", c"()I", &[]).context("detachFd")?;
        {
            use std::io::Write;
            use std::os::fd::FromRawFd;
            let mut file = std::fs::File::from_raw_fd(fd);
            file.write_all(datos).context("no se pudo escribir el APK")?;
            file.sync_all()?;
        }
        let listo = valores(env, &[], &[(c"is_pending", 0)])?;
        let nulo = std::ptr::null_mut();
        llamar_int(env, cr, c"update", c"(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I", &[jvalue { l: uri }, jvalue { l: listo }, jvalue { l: nulo }, jvalue { l: nulo }]).context("update")?;
        // (se apunta para borrarlo cuando ya esté instalado)
        if let Some(s) = llamar_obj(env, uri, c"toString", c"()Ljava/lang/String;", &[]) {
            let c = (e.v1_1.GetStringUTFChars)(env, s, std::ptr::null_mut());
            if !c.is_null() {
                let _ = std::fs::write(marca(), CStr::from_ptr(c).to_string_lossy().as_bytes());
                (e.v1_1.ReleaseStringUTFChars)(env, s, c);
            }
        }
        tracing::info!("actualizaciones: APK en Descargas ({} bytes); se abre el instalador", datos.len());
        // el instalador del sistema; si no lo hubiera, lo que abra los APK
        abrir(env, act, c"android.intent.action.INSTALL_PACKAGE", uri, Some(MIME), flags).or_else(|_| abrir(env, act, c"android.intent.action.VIEW", uri, Some(MIME), flags))
    }
}
