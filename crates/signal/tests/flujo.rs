//! Pruebas de extremo a extremo: lanza el binario real y habla con él como host y cliente.

use std::{process::Stdio, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use puente_proto::*;
use tokio::{net::TcpStream, process::Child};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Server {
    _child: Option<Child>,
    url: String,
    /// Carpeta de sus datos y registros.
    dir: std::path::PathBuf,
}

async fn server() -> Server {
    // (contra uno ya en marcha: así se prueba la imagen de Docker con sus límites)
    if let (Ok(url), Ok(dir)) = (std::env::var("PUENTE_PRUEBA_URL"), std::env::var("PUENTE_PRUEBA_DIR")) {
        return Server { _child: None, url, dir: dir.into() };
    }
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let dir = std::env::temp_dir().join(format!("puente-datos-{}-{port}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let child = tokio::process::Command::new(env!("CARGO_BIN_EXE_puente-signal"))
        .env("PUENTE_BIND", format!("127.0.0.1:{port}"))
        .env("PUENTE_PUBLIC_IP", "203.0.113.1")
        .env("TURN_SECRET", "secreto-de-prueba")
        .env("PUENTE_DATA", &dir)
        .env("PUENTE_LOGS", &dir)
        .env("PUENTE_XP_DIR", std::env::temp_dir().join(format!("puente-xp-{port}")))
        .env_remove("PUENTE_CERT")
        .env_remove("PUENTE_KEY")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let url = format!("ws://127.0.0.1:{port}/v1/ws");
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return Server { _child: Some(child), url, dir };
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("el servidor no arrancó");
}

async fn recv(ws: &mut Ws) -> ServerMsg {
    loop {
        // (sin optimizar, calcular una contraseña tarda segundos)
        let m = tokio::time::timeout(Duration::from_secs(15), ws.next())
            .await
            .expect("timeout esperando mensaje")
            .expect("conexión cerrada")
            .unwrap();
        if let Message::Text(t) = m {
            return serde_json::from_str(&t).unwrap();
        }
    }
}

async fn send(ws: &mut Ws, m: &PeerMsg) {
    ws.send(Message::Text(serde_json::to_string(m).unwrap().into())).await.unwrap();
}

/// Conecta y devuelve el socket + el nonce del challenge.
async fn connect(url: &str) -> (Ws, Vec<u8>) {
    // (el servidor del test puede tardar un instante en escuchar)
    let mut tries = 0;
    let (mut ws, _) = loop {
        match tokio_tungstenite::connect_async(url).await {
            Ok(x) => break x,
            Err(e) if tries < 50 => {
                tries += 1;
                let _ = e;
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(e) => panic!("no se pudo conectar: {e}"),
        }
    };
    match recv(&mut ws).await {
        ServerMsg::Challenge { nonce, version } => {
            assert_eq!(version, SIGNAL_VERSION);
            (ws, B64.decode(nonce).unwrap())
        }
        m => panic!("esperaba challenge, llegó {m:?}"),
    }
}

async fn host(url: &str, key: &SigningKey) -> (Ws, String) {
    let (mut ws, nonce) = connect(url).await;
    let mut msg = HOST_AUTH_CONTEXT.to_vec();
    msg.extend_from_slice(&nonce);
    let sig = key.sign(&msg);
    send(
        &mut ws,
        &PeerMsg::HostAuth {
            pubkey: B64.encode(key.verifying_key().to_bytes()),
            sig: B64.encode(sig.to_bytes()),
        },
    )
    .await;
    match recv(&mut ws).await {
        ServerMsg::Registered { host_id } => {
            assert_eq!(host_id, host_id_from_pubkey(&key.verifying_key().to_bytes()));
            (ws, host_id)
        }
        m => panic!("esperaba registered, llegó {m:?}"),
    }
}

fn key() -> SigningKey {
    SigningKey::from_bytes(&rand::random())
}

#[tokio::test]
async fn flujo_completo() {
    let srv = server().await;
    let (mut h, host_id) = host(&srv.url, &key()).await;
    let (mut c, _) = connect(&srv.url).await;

    // El cliente escribe el ID a su manera (minúsculas, sin guiones).
    send(&mut c, &PeerMsg::Connect { host_id: host_id.to_lowercase().replace('-', "") }).await;
    let ServerMsg::Waiting { session } = recv(&mut c).await else { panic!() };
    assert_eq!(recv(&mut h).await, ServerMsg::Incoming { session });

    // Mensajes opacos en ambos sentidos.
    send(&mut c, &PeerMsg::Signal { session, data: "hola-host".into() }).await;
    assert_eq!(recv(&mut h).await, ServerMsg::Signal { session, data: "hola-host".into() });
    send(&mut h, &PeerMsg::Signal { session, data: "hola-cliente".into() }).await;
    assert_eq!(recv(&mut c).await, ServerMsg::Signal { session, data: "hola-cliente".into() });

    // El cliente no puede aceptar su propia sesión.
    send(&mut c, &PeerMsg::Accept { session }).await;
    assert_eq!(recv(&mut c).await, ServerMsg::Error { code: ErrorCode::UnknownSession });

    // El host acepta → ambos reciben las mismas credenciales TURN.
    send(&mut h, &PeerMsg::Accept { session }).await;
    let ServerMsg::Accepted { turn: t1, .. } = recv(&mut h).await else { panic!() };
    let ServerMsg::Accepted { turn: t2, .. } = recv(&mut c).await else { panic!() };
    assert_eq!(t1, t2);
    assert!(t1.username.ends_with(&format!(":s{session:x}")));
    assert!(t1.urls.iter().any(|u| u == "turn:203.0.113.1:3478?transport=udp"));

    // Cierre por el cliente → el host recibe Closed.
    send(&mut c, &PeerMsg::Close { session }).await;
    assert_eq!(recv(&mut h).await, ServerMsg::Closed { session, reason: CloseReason::Closed });

    send(&mut c, &PeerMsg::Ping).await;
    assert_eq!(recv(&mut c).await, ServerMsg::Pong);
}

#[tokio::test]
async fn firma_mala_se_rechaza() {
    let srv = server().await;
    let (mut ws, _nonce) = connect(&srv.url).await;
    let k = key();
    // Firma sobre otro nonce → inválida.
    let sig = k.sign(b"puente-signal-host-auth-v1otra-cosa");
    send(
        &mut ws,
        &PeerMsg::HostAuth {
            pubkey: B64.encode(k.verifying_key().to_bytes()),
            sig: B64.encode(sig.to_bytes()),
        },
    )
    .await;
    assert_eq!(recv(&mut ws).await, ServerMsg::Error { code: ErrorCode::BadAuth });
    // La conexión se cierra tras el fallo.
    let next = tokio::time::timeout(Duration::from_secs(3), ws.next()).await.unwrap();
    assert!(matches!(next, None | Some(Ok(Message::Close(_))) | Some(Err(_))));
}

#[tokio::test]
async fn host_desconectado_y_ajenos() {
    let srv = server().await;
    let (mut c, _) = connect(&srv.url).await;
    send(&mut c, &PeerMsg::Connect { host_id: "AAAA-AAAA-AAAA-AAAA".into() }).await;
    assert_eq!(recv(&mut c).await, ServerMsg::Error { code: ErrorCode::HostOffline });

    let (mut h, host_id) = host(&srv.url, &key()).await;
    send(&mut c, &PeerMsg::Connect { host_id }).await;
    let ServerMsg::Waiting { session } = recv(&mut c).await else { panic!() };
    recv(&mut h).await; // Incoming

    // Un tercero no puede inyectar mensajes en una sesión ajena.
    let (mut intruso, _) = connect(&srv.url).await;
    send(&mut intruso, &PeerMsg::Signal { session, data: "x".into() }).await;
    assert_eq!(recv(&mut intruso).await, ServerMsg::Error { code: ErrorCode::UnknownSession });

    // Si el host se cae, el cliente se entera.
    drop(h);
    assert_eq!(recv(&mut c).await, ServerMsg::Closed { session, reason: CloseReason::PeerGone });
}

#[tokio::test]
async fn rechazo() {
    let srv = server().await;
    let (mut h, host_id) = host(&srv.url, &key()).await;
    let (mut c, _) = connect(&srv.url).await;
    send(&mut c, &PeerMsg::Connect { host_id }).await;
    let ServerMsg::Waiting { session } = recv(&mut c).await else { panic!() };
    recv(&mut h).await;
    send(&mut h, &PeerMsg::Reject { session }).await;
    assert_eq!(recv(&mut c).await, ServerMsg::Closed { session, reason: CloseReason::Rejected });
}

async fn acc(ws: &mut Ws, req: AccReq) -> AccResp {
    send(ws, &PeerMsg::Acc { req }).await;
    loop {
        if let ServerMsg::Acc { resp } = recv(ws).await {
            if resp != AccResp::Refresh {
                return resp;
            }
        }
    }
}

#[tokio::test]
async fn usuarios_y_amigos() {
    let srv = server().await;
    let (mut a, a_id) = host(&srv.url, &key()).await;
    let (mut b, b_id) = host(&srv.url, &key()).await;
    // sin usuario
    assert!(matches!(acc(&mut a, AccReq::Get).await, AccResp::Info { info } if info.name.is_none()));
    assert!(matches!(acc(&mut a, AccReq::Register { name: "zzprueba-ana".into(), label: "PC-ANA".into(), password: "clave".into() }).await, AccResp::Ok { .. }));
    assert!(matches!(acc(&mut b, AccReq::Register { name: "ZZprueba-Ana".into(), label: "x".into(), password: "clave".into() }).await, AccResp::Err { .. }));
    assert!(matches!(acc(&mut b, AccReq::Register { name: "zzprueba-bea".into(), label: "PC-BEA".into(), password: "clave".into() }).await, AccResp::Ok { .. }));
    // petición de amistad: a «a» le llega un aviso y la ve
    assert!(matches!(acc(&mut b, AccReq::FriendAdd { name: "zzprueba-ana".into() }).await, AccResp::Ok { .. }));
    let info = match acc(&mut a, AccReq::Get).await {
        AccResp::Info { info } => info,
        r => panic!("{r:?}"),
    };
    assert_eq!(info.requests_in, vec!["zzprueba-bea"]);
    acc(&mut a, AccReq::FriendAdd { name: "zzprueba-bea".into() }).await;
    // estado e invitación
    send(&mut a, &PeerMsg::Acc { req: AccReq::Status { json: r#"{"game":"Hades"}"#.into() } }).await;
    tokio::time::sleep(Duration::from_millis(200)).await; // (otra conexión: que llegue antes)
    let info = match acc(&mut b, AccReq::Get).await {
        AccResp::Info { info } => info,
        r => panic!("{r:?}"),
    };
    assert_eq!(info.friends[0].devices[0].id, a_id);
    assert!(info.friends[0].devices[0].online);
    assert!(info.friends[0].devices[0].status.contains("Hades"));
    // (esperar su respuesta: si no, se confundiría con la de la petición siguiente)
    assert!(matches!(acc(&mut a, AccReq::Invite { to: "zzprueba-bea".into(), token: "tok".into(), json: "{}".into() }).await, AccResp::Ok { .. }));
    loop {
        if let ServerMsg::Acc { resp: AccResp::Invite { from, host_id, token, .. } } = recv(&mut b).await {
            assert_eq!((from.as_str(), host_id.as_str(), token.as_str()), ("zzprueba-ana", a_id.as_str(), "tok"));
            break;
        }
    }
    // código de partida
    assert!(matches!(acc(&mut a, AccReq::RegisterCode { code: "PRUEBA1".into(), ttl_secs: 600, json: "{}".into() }).await, AccResp::Ok { .. }));
    assert!(matches!(acc(&mut b, AccReq::ResolveCode { code: "prueba1".into() }).await, AccResp::Code { host_id: Some(h), .. } if h == a_id));
    let _ = b_id;
}

/// Espera la siguiente XP que llegue (saltándose lo demás).
async fn next_xp(ws: &mut Ws) -> (String, serde_json::Value, Vec<String>) {
    loop {
        match tokio::time::timeout(Duration::from_secs(10), recv(ws)).await.expect("no llegó la XP") {
            ServerMsg::Acc { resp: AccResp::Xp { user, json, news } } => return (user, serde_json::from_str(&json).unwrap(), news),
            _ => {}
        }
    }
}

#[tokio::test]
async fn xp_niveles_medallas_tareas_y_ranking() {
    let srv = server().await;
    let (mut a, _) = host(&srv.url, &key()).await;
    let (mut b, _) = host(&srv.url, &key()).await;
    assert!(matches!(acc(&mut a, AccReq::Register { name: "zzprueba-xa".into(), label: "PC".into(), password: "clave".into() }).await, AccResp::Ok { .. }));
    assert!(matches!(acc(&mut b, AccReq::Register { name: "zzprueba-xb".into(), label: "PC".into(), password: "clave".into() }).await, AccResp::Ok { .. }));
    acc(&mut b, AccReq::FriendAdd { name: "zzprueba-xa".into() }).await;
    acc(&mut a, AccReq::FriendAdd { name: "zzprueba-xb".into() }).await;
    // a juega 2 h en el PC de b, con b
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let ev = serde_json::json!({ "id": "p1", "kind": "jugar", "start": now - 7200, "secs": 7200, "hour": 6, "others": ["zzprueba-xb"], "pc": "zzprueba-xb" });
    send(&mut a, &PeerMsg::Acc { req: AccReq::Xp { json: ev.to_string() } }).await;
    let (user, v, news) = next_xp(&mut a).await;
    assert_eq!(user, "zzprueba-xa");
    assert!(v["xp"].as_u64().unwrap() >= 230, "{v}");
    for m in ["medalla:primer_puente:1", "medalla:invitado:1", "medalla:madrugador:1", "medalla:embajador:1"] {
        assert!(news.iter().any(|n| n == m), "falta {m}: {news:?}");
    }
    assert!(v["tasks"]["daily"].as_array().unwrap().len() == 3);
    assert!(v["ledger"].as_array().unwrap().len() >= 3);
    // reenviar el mismo hecho no suma
    let xp1 = v["xp"].as_u64().unwrap();
    send(&mut a, &PeerMsg::Acc { req: AccReq::Xp { json: ev.to_string() } }).await;
    // b hace su primera captura (+50) y ve el perfil de a (sin historial ni tareas)
    send(&mut b, &PeerMsg::Acc { req: AccReq::Xp { json: r#"{"id":"c1","kind":"funcion","detail":"captura"}"#.into() } }).await;
    let (_, vb, _) = next_xp(&mut b).await;
    assert!(vb["xp"].as_u64().unwrap() >= 50, "{vb}"); // (+75 si «Haz una captura» es tarea de hoy)
    send(&mut b, &PeerMsg::Acc { req: AccReq::GetXp { user: "zzprueba-xa".into() } }).await;
    let (_, va, _) = next_xp(&mut b).await;
    assert_eq!(va["xp"].as_u64().unwrap(), xp1);
    assert!(va.get("ledger").is_none() && va.get("tasks").is_none());
    // ranking
    send(&mut b, &PeerMsg::Acc { req: AccReq::GetXp { user: "@amigos".into() } }).await;
    let (u, r, _) = next_xp(&mut b).await;
    assert_eq!(u, "@amigos");
    assert_eq!(r["rows"][0]["user"], "zzprueba-xa");
    assert_eq!(r["rows"][1]["user"], "zzprueba-xb");
    // a se oculta del ranking
    send(&mut a, &PeerMsg::Acc { req: AccReq::Xp { json: r#"{"id":"h1","kind":"privacidad","detail":"rank","full":true}"#.into() } }).await;
    let (_, v, _) = next_xp(&mut a).await;
    assert_eq!(v["hide_rank"], true);
    send(&mut b, &PeerMsg::Acc { req: AccReq::GetXp { user: "@global".into() } }).await;
    let (_, r, _) = next_xp(&mut b).await;
    assert!(r["rows"].as_array().unwrap().iter().all(|x| x["user"] != "zzprueba-xa"), "{r}");
    // Steam con una respuesta falsa: error, sin conectar
    send(&mut a, &PeerMsg::Acc { req: AccReq::Xp { json: r#"{"id":"s1","kind":"steam_link","detail":"openid.mode=id_res"}"#.into() } }).await;
    loop {
        match tokio::time::timeout(Duration::from_secs(10), recv(&mut a)).await.unwrap() {
            ServerMsg::Acc { resp: AccResp::Err { what, msg } } if what == "xp" => {
                assert!(msg.contains("Steam"), "{msg}");
                break;
            }
            _ => {}
        }
    }
}

/// Un cliente que no lee y repite una orden rechazada no puede parar a los demás.
#[tokio::test]
async fn quien_no_lee_no_para_el_servidor() {
    let srv = server().await;
    let (mut h, host_id) = host(&srv.url, &key()).await;
    let (mut malo, _) = connect(&srv.url).await;
    send(&mut malo, &PeerMsg::Connect { host_id: host_id.clone() }).await;
    let ServerMsg::Waiting { session } = recv(&mut malo).await else { panic!() };
    recv(&mut h).await;
    let txt = serde_json::to_string(&PeerMsg::Accept { session }).unwrap();
    // (hasta llenar la red: a partir de ahí el servidor ya no puede contestarle)
    let _ = tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            if malo.send(Message::Text(txt.clone().into())).await.is_err() {
                break;
            }
        }
    })
    .await;
    let (mut c, _) = connect(&srv.url).await;
    send(&mut c, &PeerMsg::Connect { host_id }).await;
    assert!(matches!(recv(&mut c).await, ServerMsg::Waiting { .. }));
    send(&mut h, &PeerMsg::Accept { session }).await;
    loop {
        if matches!(recv(&mut h).await, ServerMsg::Accepted { .. }) {
            break;
        }
    }
}

/// Las plazas de una red vuelven al cerrar, y nombres ya cogidos no gastan las altas del día.
#[tokio::test]
async fn plazas_y_altas() {
    let srv = server().await;
    for _ in 0..3 {
        let mut v = Vec::new();
        for _ in 0..8 {
            v.push(connect(&srv.url).await.0);
        }
        drop(v);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let (mut a, _) = host(&srv.url, &key()).await;
    assert!(matches!(acc(&mut a, AccReq::Register { name: "ana".into(), label: "".into(), password: "clave".into() }).await, AccResp::Ok { .. }));
    let (mut b, _) = host(&srv.url, &key()).await;
    for _ in 0..6 {
        assert!(matches!(acc(&mut b, AccReq::Register { name: "ana".into(), label: "".into(), password: "clave".into() }).await, AccResp::Err { .. }));
    }
    assert!(matches!(acc(&mut b, AccReq::Register { name: "bea".into(), label: "".into(), password: "clave".into() }).await, AccResp::Ok { .. }));
}

/// Una negociación normal pasa; una que Noise no podría haber cifrado, no.
#[tokio::test]
async fn tope_de_la_negociacion() {
    let srv = server().await;
    let (mut h, host_id) = host(&srv.url, &key()).await;
    let (mut c, _) = connect(&srv.url).await;
    send(&mut c, &PeerMsg::Connect { host_id }).await;
    let ServerMsg::Waiting { session } = recv(&mut c).await else { panic!() };
    recv(&mut h).await;
    send(&mut c, &PeerMsg::Signal { session, data: "x".repeat(87_380) }).await;
    assert!(matches!(recv(&mut h).await, ServerMsg::Signal { data, .. } if data.len() == 87_380));
    send(&mut c, &PeerMsg::Signal { session, data: "x".repeat(90_200) }).await;
    assert_eq!(recv(&mut c).await, ServerMsg::Error { code: ErrorCode::BadMessage });
}

/// Los tickets tienen tope por red aunque cada uno venga de un PC nuevo.
#[tokio::test]
async fn tope_de_tickets_por_red() {
    let srv = server().await;
    for i in 0..11 {
        let (mut h, _) = host(&srv.url, &key()).await;
        let r = acc(&mut h, AccReq::TicketNew { category: "prueba".into(), text: "hola".into(), diag: String::new() }).await;
        assert_eq!(matches!(r, AccResp::Ok { .. }), i < 10, "ticket {i}: {r:?}");
    }
}

/// Registros: solo de los PCs permitidos, y se contesta a los demás sin leer lo que mandan.
#[tokio::test]
async fn registros_con_permiso() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let srv = server().await;
    let k = key();
    let pk = k.verifying_key().to_bytes();
    let id = host_id_from_pubkey(&pk);
    let addr = srv.url.trim_start_matches("ws://").split('/').next().unwrap().to_string();
    let post = |len: usize, body: Vec<u8>| {
        let (addr, k) = (addr.clone(), k.clone());
        async move {
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
            let sig = k.sign(&log_upload_message(ts, "puente.log", &body));
            let mut s = TcpStream::connect(addr).await.unwrap();
            let head = format!("POST /v1/registro/puente.log HTTP/1.1\r\nhost: x\r\nconnection: close\r\nx-puente-clave: {}\r\nx-puente-firma: {}\r\nx-puente-hora: {ts}\r\ncontent-length: {len}\r\n\r\n", B64.encode(pk), B64.encode(sig.to_bytes()));
            s.write_all(head.as_bytes()).await.unwrap();
            s.write_all(&body).await.unwrap();
            let mut b = [0u8; 64];
            let n = tokio::time::timeout(Duration::from_secs(3), s.read(&mut b)).await.expect("sin respuesta").unwrap();
            String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("").to_string()
        }
    };
    // dice que manda 1 MB y no manda nada: respuesta al momento
    assert_eq!(post(1_000_000, vec![]).await, "403");
    let list = srv.dir.join("permitidos.txt");
    let old = std::fs::read_to_string(&list).unwrap_or_default();
    std::fs::write(&list, format!("{old}{id}\n")).unwrap();
    assert_eq!(post(5, b"hola\n".to_vec()).await, "204");
    assert_eq!(std::fs::read(srv.dir.join(&id).join("puente.log")).unwrap(), b"hola\n");
}
