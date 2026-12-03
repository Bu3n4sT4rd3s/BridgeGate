# Spec XP · niveles · medallas (2026-12-03) — APROBADA 2026-12-03

Respuestas del usuario: XP por **uso de Puente + horas fuera + logros de plataformas + tareas diarias/semanales**;
**cuenta todo el historial** al conectar una plataforma; nivel y medallas **visibles para todos + ranking**, con opción
de **ocultarse del ranking**; la lista de medallas la propone Claude (abajo) y el usuario elige.

## 1. Principios
- La XP la **calcula y guarda el servidor** (`crates/signal`), nunca el PC. El PC envía *hechos* («jugué 42 min a X»), el servidor decide la XP.
- Registro de movimientos (libro de XP) por cuenta: cada entrada `{id, fecha, fuente, detalle, xp}`; `id` único → reenviar no duplica. Se puede recalcular todo si cambian los valores.
- Datos fiables (servidor los comprueba: Steam, RetroAchievements, sesiones de Puente) pesan más que los datos que solo dice el PC (horas locales, GOG).
- **Sin topes** (decisión del usuario), salvo: primera vez de cada función (una vez) y tareas (3 diarias, 3 semanales). Sí se mantiene que las horas locales solo cuentan con actividad (teclado/ratón/mando en los últimos 10 min).

## 2. Niveles
- XP total para llegar al nivel L: `36 · L²` → nv 10 = 3 600 · nv 25 = 22 500 · nv 50 = 90 000 · nv 100 = 360 000. Sin nivel máximo.
- **9 rangos, el último en el nivel 100** (decisión del usuario 2026-12-03). Regla: cada salto se repite dos veces y luego crece 5 niveles (5, 5, 10, 10, 15, 15, 20, 20). Tope a unos 2 años de juego activo. Nombres elegidos por el usuario (2026-12-03); las insignias las decide el diseño P3R:
  | Rango | Desde nivel | XP | A ~500 XP/día |
  |---|---|---|---|
  | 1 Cojo | 1 | 0 | al empezar |
  | 2 Algo es algo | 5 | 900 | 2 días |
  | 3 Ni tan mal | 10 | 3 600 | 1 semana |
  | 4 Le sabes | 20 | 14 400 | ~1 mes |
  | 5 Basado | 30 | 32 400 | ~2 meses |
  | 6 Gaymer | 45 | 72 900 | ~5 meses |
  | 7 Agarra la pala | 60 | 129 600 | ~8,5 meses |
  | 8 Madre el bicho | 80 | 230 400 | ~15 meses |
  | 9 Nada más que ver | 100 | 360 000 | ~2 años (muy activo ~15 meses; casual ~6,5 años) |
  Los niveles siguen subiendo después del 100. Vista: `rank`, `rank_name`, `rank_from`, `rank_next`, `ranks`; aviso `rango:N:nombre`.
- Ejemplo con historial: 2 000 h en Steam + 500 logros normales ≈ 17 500 XP → nivel ~22 (rango 4, Le sabes). Un usuario nuevo llega a nv 5-8 en su primera semana.

## 3. Fuentes de XP (valores iniciales, ajustables)
| Fuente | XP | Topes / condiciones | Fiable |
|---|---|---|---|
| Hora en sesión de Puente (jugando en otro PC o recibiendo) | 60/h | los dos PCs lo informan, cuenta el menor | sí |
| Hora jugando con otra cuenta (jugar juntos/sala) | +30/h extra | — | sí |
| Primera vez de cada función (mando, voz, clip, archivo, overlay…) | 50 c/u | una vez | sí |
| Hora de juego detectada fuera de Puente (cualquier tienda) | 20/h | deja de contar si no hay teclado/ratón/mando en 10 min | no |
| Hora de historial de Steam (al conectar y en cada sincronización) | 5/h | sin tope (se pidió todo el historial) | sí |
| Logro de Steam / RetroAchievements según % de jugadores que lo tienen | >50 %: 5 · 20-50 %: 10 · 5-20 %: 25 · 1-5 %: 50 · <1 %: 100 | — | sí |
| Logro de GOG (leído del PC) | mitad que Steam | — | no |
| Juego completado al 100 % de logros | 200 | — | según plataforma |
| Tarea diaria | 50-100 | 3 al día | sí |
| Tarea semanal | 300-500 | 3 a la semana | sí |
| Racha: días seguidos con alguna tarea hecha | +10 % a las tareas por cada 7 días | — | sí |

Horas locales vs Steam: si un juego de Steam está conectado, sus horas salen de Steam (fiables) y la detección local de ese juego no suma, para no contar dos veces.

## 4. Plataformas
| Plataforma | Cómo se conecta | Qué da | Cada cuánto |
|---|---|---|---|
| **Steam** | Botón «Conectar Steam» → login oficial de Steam (OpenID) en el navegador → el servidor recibe el SteamID comprobado | horas por juego, logros + rareza, nº de juegos | al conectar y cada 6 h |
| **RetroAchievements** | usuario + su clave de API (de su web) | logros (normales y hardcore) | cada 6 h |
| **GOG Galaxy** | automático si está instalado: el PC lee `C:\ProgramData\GOG.com\Galaxy\storage\galaxy-2.0.db` | horas y logros | al abrir Puente y cada hora |
| **Epic** | automático: lista de instalados (manifiestos del launcher) | solo qué juegos tienes (para medallas de colección); horas por detección local | al abrir Puente |
| **Cualquier juego** | detección del proceso (ya existe en la biblioteca) | horas | continuo |
| Xbox / PlayStation | **más adelante**: solo hay APIs no oficiales que se rompen | — | — |

- Steam necesita que el perfil y los «detalles de juegos» sean **públicos**; si no, Puente avisa y explica cómo cambiarlo.
- Steam necesita una **clave de API de Steam** para el servidor (gratis, steamcommunity.com/dev/apikey, con cualquier cuenta de Steam). → la tiene que crear el usuario.
- Mac: Steam/RA igual (son del servidor); GOG y detección local se hacen más tarde.

### 4b. «Estas son tus cuentas» (pedido el 2026-12-03)
- Al tener cuenta (o al abrir la versión nueva), una ventana enseña lo que Puente encuentra en el PC: la cuenta de Steam con la que se entra (`config/loginusers.vdf`, la más reciente), el usuario de RetroAchievements de RetroArch (`cheevos_username` en `retroarch.cfg`) y los juegos de cada tienda. «Conectar» lo enlaza todo; también en Mi perfil › Plataformas.
- **Una cuenta de cada plataforma solo puede estar en una cuenta de Puente** (lo comprueba el servidor). La de Steam vista en el PC queda «sin comprobar»; si otra cuenta de Puente la conecta con el inicio de sesión de Steam (comprobada), se queda con ella.
- RetroAchievements sin clave propia usa la del servidor (`RA_API_KEY` en `servidor/.env`; pendiente de que el usuario la cree).

## 5. Ranking y privacidad
- Rankings: **global**, **semanal** (XP ganada esta semana) y **entre amigos**.
- Por defecto todo visible. En Perfil › Privacidad: «Ocultarme del ranking» (el nivel y las medallas siguen saliendo en tu perfil) y «Ocultar mis juegos y horas de plataformas» (se ve el nivel, no de dónde sale).
- Las cuentas que se ocultan desaparecen del ranking enseguida (el servidor lo filtra, no el PC).

## 6. Medallas propuestas (36) — marcar las que se quedan
Varias tienen niveles **bronce / plata / oro**.

**Puente**
1. **Primer puente** — primera sesión en otro PC.
2. **Kilómetros** — horas en sesión: 10 / 100 / 500 h.
3. **Sin cables** — jugar a 60 fps+ durante 1 h por internet (no LAN).
4. **Señal débil** — terminar 1 h de sesión con red mala (la adaptación de calidad entró en juego).
5. **Madrugador / Noctámbulo** — sesión empezada entre 5-8 h / 2-5 h.
6. **Encendido a distancia** — despertar un PC apagado desde fuera.
7. **Multiplataforma** — jugar desde un Mac.
8. **Políglota del teclado** — sesión con distribuciones de teclado distintas en cada PC.
9. **Director** — guardar 10 / 50 / 200 clips.
10. **Fotógrafo** — 25 / 100 / 500 capturas.
11. **Mensajero** — enviar 10 archivos.
12. **Explorador** — usar cada función de Puente al menos una vez.

**Social**
13. **Anfitrión** — otra cuenta juega en tu PC: 1 / 10 / 50 veces.
14. **Invitado** — jugar en el PC de otra cuenta.
15. **Cooperativo** — horas jugando juntos: 5 / 50 / 200 h.
16. **Sala llena** — sala con el máximo de jugadores.
17. **Charlatán** — 10 h con chat de voz.
18. **Espectador** — ver 5 sesiones ajenas.
19. **Embajador** — 1 / 5 / 15 amigos añadidos.
20. **Votación democrática** — ganar 10 votaciones de grupo.

**Juego (cualquier plataforma)**
21. **Coleccionista** — juegos entre todas las tiendas: 50 / 200 / 500.
22. **Veterano** — horas totales jugadas: 100 / 1 000 / 5 000 h.
23. **Monotemático** — 500 h en un mismo juego.
24. **Variado** — 10 juegos distintos en una semana.
25. **Retro** — 10 h en emuladores.
26. **Maratón** — 6 h seguidas en un juego (con actividad).
27. **Cazador de logros** — logros totales: 100 / 1 000 / 5 000.
28. **Rareza** — un logro que tiene menos del 1 % de jugadores.
29. **Perfeccionista** — 1 / 10 / 50 juegos al 100 %.
30. **Hardcore** — logro hardcore en RetroAchievements.
31. **Multitienda** — juegos en 3 tiendas distintas.

**Constancia**
32. **Racha** — 7 / 30 / 100 días seguidos con tarea hecha.
33. **Semana completa** — todas las tareas semanales de una semana.
34. **Aniversario** — 1 año con cuenta en Puente.
35. **Fundador** — cuenta creada antes de la versión pública (solo los primeros).
36. **Probador** — haber enviado un ticket de soporte que llevó a un arreglo (la da el admin a mano).

## 6b. Medallas de género y saga (pedidas el 2026-12-03)
- Se reconocen por el nombre del juego (`crates/signal/src/categorias.rs`): juegos de Steam (con horas), jugados fuera de Puente (con horas) e instalados en los PCs de la cuenta (la app manda la lista una vez al día).
- **Géneros** (10): shooters, MOBA, lucha, carreras, soulslike, estrategia, MMO, supervivencia, deportes, terror. Bronce/plata/oro con **50 / 250 / 1000 h** en juegos de ese tipo **o** **3 / 6 / 10 juegos distintos** (lo que llegue antes).
- **Sagas** (42): FIFA/EA FC, Persona, Shin Megami Tensei, Final Fantasy, Call of Duty, Assassin's Creed, Resident Evil, GTA, The Elder Scrolls, Fallout, Battlefield, Far Cry, Yakuza, FromSoftware, Kingdom Hearts, Metal Gear, Tomb Raider, Batman Arkham, Dragon Ball, Need for Speed, Total War, Civilization, Monster Hunter, Tales of, Mass Effect, Borderlands, Hitman, Sonic, Star Wars, LEGO, Los Sims, Diablo, Trails/Kiseki, Dragon Quest, Silent Hill, Devil May Cry, Halo, Pokémon, Zelda, Mario, Metroid, Crash y Spyro. **3 / 5 / 8 juegos distintos** de la saga (un solo juego nunca basta).
- En el perfil: las de **saga son secretas** (no se ven ni cuentan en el total hasta conseguirlas; decisión del usuario 2026-12-03); las de género bloqueadas solo salen si ya hay algún juego de ese tipo. Añadir un género o saga = una línea en `CATS`.

## 7. Tareas diarias/semanales (ejemplos; el servidor elige al azar de la lista)
Diarias: jugar 30 min · hacer una captura · jugar a un juego que no tocabas desde hace 7 días · 20 min en sesión de Puente · conseguir un logro.
Semanales: 3 h jugando juntos · 5 juegos distintos · 1 clip y compartirlo · 10 logros · conectarse desde otro PC 3 días.

## 8. Dónde se ve
- Perfil: nivel, barra de XP, rango, medallas (fijar hasta 3 destacadas), plataformas conectadas.
- Aviso al subir de nivel / conseguir medalla (también en el overlay, sin cortar el juego).
- Pestaña Ranking. Historial de XP («+60 sesión en PC2»).
- Aspecto visual: lo define el rediseño P3R (otra sesión); aquí solo los datos y pantallas.

## 9. Fases
- **X1** servidor: libro de XP, niveles, eventos de Puente (sesiones, funciones), medallas de Puente, API para leer el perfil. Perfil básico en la app.
- **X2** horas locales (detección con actividad, topes) + Epic/GOG locales.
- **X3** Steam (OpenID + sincronización) + RetroAchievements.
- **X4** tareas diarias/semanales + rachas.
- **X5** rankings + privacidad + avisos en el overlay.
- **X6** integrar con el diseño P3R.

## 10. Dudas abiertas
- Clave de API de Steam: la tiene que crear el usuario.
- Nombres de los rangos e insignias: diseño.
- ¿Las medallas se pueden perder? (propuesta: no).

## 11. Estado (2026-12-03)
- **X1-X5 hechas** (v282 = X1; X2-X5 en la siguiente). Servidor: `crates/signal/src/xp.rs` (libro, tareas, medallas, ranking) y `plataformas.rs` (Steam, RetroAchievements). App: `app/src/xp.rs` (hechos, vigilante de horas, inicio de sesión de Steam) y `ui/perfil.rs` (nivel, medallas, tareas, plataformas, privacidad, ranking).
- Decisiones técnicas:
  - **Steam**: OpenID oficial; Steam vuelve a `http://127.0.0.1:<puerto>/steam` (la app escucha un momento) y el servidor comprueba la respuesta con Steam (`check_authentication`) → SteamID verificado. Así no hace falta una web pública con certificado. Clave de la Web API en `servidor/.env` (`STEAM_API_KEY`). Sincroniza al conectar y cada 6 h; % global de logros guardado 7 días en `datos/xp/steam-global/`.
  - **RetroAchievements**: usuario + clave de su web; el servidor no puede comprobar que la cuenta es suya (cualquiera podría poner otro usuario).
  - **GOG**: no se lee su base de datos (horas/logros); sus juegos cuentan para Coleccionista/Multitienda y sus horas por la detección local, como Epic.
  - **Horas locales**: hilo `xp-tiempo` cada 30 s; juego = proceso dentro de la carpeta de un juego de la biblioteca; actividad = `GetLastInputInfo` o cambios en mandos XInput en 10 min; no cuenta si el PC está prestado (`BUSY_HOST`). Se envía al cerrar el juego o cada 30 min.
  - Tareas: día = UTC+1; 3 diarias (75 XP) y 3 semanales (400 XP) elegidas por hash(usuario, periodo); racha +10 % cada 7 días.
  - Medallas aún sin medir: Sin cables, Señal débil, Charlatán, Espectador, Votación democrática (no están en la lista); Sala llena existe pero la app aún no manda `full`.
- **X6 (para la sesión de diseño P3R)**: los datos salen de `crate::xp::get(usuario)` (`""` = yo) → JSON `{xp, level, from, to, hours, week_xp, badges:[{id,name,desc,tier,tiers,value,next,ts}], platforms:{steam,ra,stores}, ledger, tasks:{daily,weekly,streak,bonus}, hide_rank, hide_platforms}` y rankings con `get("@global" | "@semanal" | "@amigos")` → `{rows:[{pos,user,xp,level,me,hidden}], total}`. Avisos: `xp::take_news()`. La UI actual (`xp_ui` en `ui/perfil.rs`) es provisional; los iconos de medallas/rangos los decide el diseño.
