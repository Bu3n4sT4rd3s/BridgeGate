//! Medallas por género y por saga (diseno/spec-xp.md §6b). Los juegos se reconocen por el nombre
//! (Steam con sus horas, los jugados fuera de Puente y los instalados en el PC). Nunca basta con un
//! solo juego de una saga: hacen falta varios. Para un género vale lo que llegue antes: muchas
//! horas en juegos de ese tipo o muchos juegos distintos.

use crate::xp::Prog;
use std::collections::{BTreeMap, BTreeSet};

pub struct Cat {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// true = saga (cuenta juegos distintos); false = género (horas o juegos).
    pub saga: bool,
    /// Trozos del nombre normalizado (minúsculas, sin tildes ni signos, con espacios a los lados).
    pub pats: &'static [&'static str],
}

pub const HORAS_GENERO: [u64; 3] = [50, 250, 1000];
pub const JUEGOS_GENERO: [u64; 3] = [3, 6, 10];
pub const JUEGOS_SAGA: [u64; 3] = [3, 5, 8];

/// Lo que no es un juego (bandas sonoras, demos, servidores…).
const NO_JUEGO: &[&str] = &[" soundtrack ", " ost ", " demo ", " dedicated server ", " sdk ", " playtest ", " test server ", " artbook ", " wallpaper ", " benchmark "];

pub const CATS: &[Cat] = &[
    // ---------------------------------------------------------------- géneros
    Cat { id: "g_shooter", name: "Gatillo fácil", desc: "Shooters (FPS y en tercera persona)", saga: false, pats: &[
        " counter strike ", " valorant ", " fortnite ", " apex legends ", " call of duty ", " battlefield ", " overwatch ", " rainbow six ", " pubg ",
        " playerunknown ", " destiny ", " halo ", " team fortress ", " escape from tarkov ", " doom ", " titanfall ", " left 4 dead ", " borderlands ",
        " far cry ", " hunt showdown ", " the finals ", " splitgate ", " paladins ", " insurgency ", " hell let loose ", " ready or not ", " payday ",
        " quake ", " wolfenstein ", " crysis ", " bioshock ", " metro 2033 ", " metro last light ", " metro exodus ", " marvel rivals ", " xdefiant ",
        " helldivers ", " warframe ", " delta force ", " arc raiders ", " gears of war ", " gears 5 ", " sniper elite ", " squad ",
    ] },
    Cat { id: "g_moba", name: "Carrilero", desc: "MOBA", saga: false, pats: &[
        " league of legends ", " dota ", " smite ", " heroes of the storm ", " deadlock ", " pokemon unite ", " predecessor ", " arena of valor ",
        " heroes of newerth ", " battlerite ", " mobile legends ",
    ] },
    Cat { id: "g_lucha", name: "Luchador", desc: "Juegos de lucha", saga: false, pats: &[
        " street fighter ", " tekken ", " mortal kombat ", " guilty gear ", " dragon ball fighterz ", " super smash ", " blazblue ", " soulcalibur ",
        " king of fighters ", " granblue fantasy versus ", " brawlhalla ", " multiversus ", " injustice ", " dead or alive ", " under night ",
        " melty blood ", " fatal fury ", " samurai shodown ", " killer instinct ", " 2xko ", " sparking zero ",
    ] },
    Cat { id: "g_carreras", name: "Piloto", desc: "Juegos de carreras", saga: false, pats: &[
        " forza ", " gran turismo ", " need for speed ", " assetto corsa ", " iracing ", " dirt rally ", " dirt 4 ", " dirt 5 ", " trackmania ",
        " the crew ", " mario kart ", " burnout ", " project cars ", " grid ", " wrc ", " f1 2", " f1 24 ", " f1 25 ", " beamng ", " automobilista ",
        " rfactor ", " wreckfest ", " ride 4 ", " ride 5 ", " motogp ", " le mans ultimate ", " crash team racing ",
    ] },
    Cat { id: "g_souls", name: "Morir y repetir", desc: "Soulslike", saga: false, pats: &[
        " dark souls ", " elden ring ", " bloodborne ", " sekiro ", " demon s souls ", " lies of p ", " nioh ", " lords of the fallen ", " mortal shell ",
        " the surge ", " wo long ", " remnant ", " salt and sanctuary ", " code vein ", " black myth ", " thymesia ", " khazan ",
    ] },
    Cat { id: "g_estrategia", name: "Estratega", desc: "Estrategia", saga: false, pats: &[
        " civilization ", " age of empires ", " age of mythology ", " starcraft ", " total war ", " crusader kings ", " europa universalis ",
        " hearts of iron ", " stellaris ", " xcom ", " company of heroes ", " anno 1", " dawn of war ", " command conquer ", " command and conquer ",
        " homeworld ", " victoria 3 ", " victoria ii ", " humankind ", " endless legend ", " frostpunk ", " they are billions ", " northgard ",
        " warcraft iii ",
    ] },
    Cat { id: "g_mmo", name: "Vecino de servidor", desc: "MMO", saga: false, pats: &[
        " world of warcraft ", " final fantasy xiv ", " guild wars ", " elder scrolls online ", " black desert ", " lost ark ", " new world ",
        " runescape ", " albion online ", " throne and liberty ", " old republic ", " lord of the rings online ", " eve online ", " blade soul ",
        " neverwinter ", " dofus ", " metin2 ", " maplestory ",
    ] },
    Cat { id: "g_supervivencia", name: "Superviviente", desc: "Supervivencia y mundo abierto para construir", saga: false, pats: &[
        " minecraft ", " terraria ", " rust ", " ark survival ", " valheim ", " dayz ", " 7 days to die ", " palworld ", " don t starve ",
        " subnautica ", " the forest ", " sons of the forest ", " enshrouded ", " conan exiles ", " grounded ", " raft ", " green hell ",
        " the long dark ", " project zomboid ", " v rising ", " core keeper ", " no man s sky ", " once human ", " icarus ",
    ] },
    Cat { id: "g_deportes", name: "Deportista", desc: "Deportes", saga: false, pats: &[
        " fifa ", " ea sports fc ", " ea fc ", " nba 2k ", " madden ", " pro evolution soccer ", " efootball ", " rocket league ",
        " football manager ", " nhl ", " mlb the show ", " tony hawk ", " pga tour ", " ufc ", " wwe 2k ", " top spin ", " tennis world tour ",
    ] },
    Cat { id: "g_terror", name: "Sin miedo", desc: "Terror", saga: false, pats: &[
        " resident evil ", " silent hill ", " outlast ", " amnesia ", " dead space ", " alien isolation ", " phasmophobia ", " dead by daylight ",
        " the evil within ", " until dawn ", " layers of fear ", " five nights at freddy ", " lethal company ", " texas chain saw ", " visage ",
        " signalis ", " little nightmares ", " the quarry ",
    ] },
    // ---------------------------------------------------------------- sagas
    Cat { id: "s_fifa", name: "FIFA / EA FC", desc: "Juegos de la saga FIFA / EA Sports FC", saga: true, pats: &[" fifa ", " ea sports fc ", " ea fc "] },
    Cat { id: "s_persona", name: "Persona", desc: "Juegos de la saga Persona", saga: true, pats: &[" persona "] },
    Cat { id: "s_smt", name: "Shin Megami Tensei", desc: "Juegos de Shin Megami Tensei", saga: true, pats: &[" shin megami tensei ", " soul hackers ", " devil summoner "] },
    Cat { id: "s_ff", name: "Final Fantasy", desc: "Juegos de la saga Final Fantasy", saga: true, pats: &[" final fantasy "] },
    Cat { id: "s_cod", name: "Call of Duty", desc: "Juegos de la saga Call of Duty", saga: true, pats: &[" call of duty "] },
    Cat { id: "s_ac", name: "Assassin's Creed", desc: "Juegos de la saga Assassin's Creed", saga: true, pats: &[" assassin s creed "] },
    Cat { id: "s_re", name: "Resident Evil", desc: "Juegos de la saga Resident Evil", saga: true, pats: &[" resident evil ", " biohazard "] },
    Cat { id: "s_gta", name: "Grand Theft Auto", desc: "Juegos de la saga GTA", saga: true, pats: &[" grand theft auto ", " gta "] },
    Cat { id: "s_tes", name: "The Elder Scrolls", desc: "Juegos de The Elder Scrolls", saga: true, pats: &[" elder scrolls ", " skyrim ", " oblivion ", " morrowind "] },
    Cat { id: "s_fallout", name: "Fallout", desc: "Juegos de la saga Fallout", saga: true, pats: &[" fallout "] },
    Cat { id: "s_bf", name: "Battlefield", desc: "Juegos de la saga Battlefield", saga: true, pats: &[" battlefield "] },
    Cat { id: "s_farcry", name: "Far Cry", desc: "Juegos de la saga Far Cry", saga: true, pats: &[" far cry "] },
    Cat { id: "s_yakuza", name: "Yakuza / Like a Dragon", desc: "Juegos de Yakuza, Like a Dragon y Judgment", saga: true, pats: &[" yakuza ", " like a dragon ", " judgment "] },
    Cat { id: "s_fromsoft", name: "FromSoftware", desc: "Souls, Elden Ring, Sekiro, Bloodborne, Armored Core", saga: true, pats: &[" dark souls ", " elden ring ", " sekiro ", " bloodborne ", " armored core ", " demon s souls "] },
    Cat { id: "s_kh", name: "Kingdom Hearts", desc: "Juegos de Kingdom Hearts", saga: true, pats: &[" kingdom hearts "] },
    Cat { id: "s_mgs", name: "Metal Gear", desc: "Juegos de Metal Gear", saga: true, pats: &[" metal gear "] },
    Cat { id: "s_tomb", name: "Tomb Raider", desc: "Juegos de Tomb Raider", saga: true, pats: &[" tomb raider "] },
    Cat { id: "s_batman", name: "Batman Arkham", desc: "Juegos de Batman Arkham", saga: true, pats: &[" arkham "] },
    Cat { id: "s_db", name: "Dragon Ball", desc: "Juegos de Dragon Ball", saga: true, pats: &[" dragon ball "] },
    Cat { id: "s_nfs", name: "Need for Speed", desc: "Juegos de Need for Speed", saga: true, pats: &[" need for speed "] },
    Cat { id: "s_totalwar", name: "Total War", desc: "Juegos de Total War", saga: true, pats: &[" total war "] },
    Cat { id: "s_civ", name: "Civilization", desc: "Juegos de Civilization", saga: true, pats: &[" civilization "] },
    Cat { id: "s_mh", name: "Monster Hunter", desc: "Juegos de Monster Hunter", saga: true, pats: &[" monster hunter "] },
    Cat { id: "s_tales", name: "Tales of", desc: "Juegos de la saga Tales of", saga: true, pats: &[" tales of "] },
    Cat { id: "s_me", name: "Mass Effect", desc: "Juegos de Mass Effect", saga: true, pats: &[" mass effect "] },
    Cat { id: "s_borderlands", name: "Borderlands", desc: "Juegos de Borderlands", saga: true, pats: &[" borderlands ", " tiny tina "] },
    Cat { id: "s_hitman", name: "Hitman", desc: "Juegos de Hitman", saga: true, pats: &[" hitman "] },
    Cat { id: "s_sonic", name: "Sonic", desc: "Juegos de Sonic", saga: true, pats: &[" sonic "] },
    Cat { id: "s_starwars", name: "Star Wars", desc: "Juegos de Star Wars", saga: true, pats: &[" star wars "] },
    Cat { id: "s_lego", name: "LEGO", desc: "Juegos de LEGO", saga: true, pats: &[" lego "] },
    Cat { id: "s_sims", name: "Los Sims", desc: "Juegos de Los Sims", saga: true, pats: &[" the sims ", " los sims "] },
    Cat { id: "s_diablo", name: "Diablo", desc: "Juegos de Diablo", saga: true, pats: &[" diablo "] },
    Cat { id: "s_trails", name: "The Legend of Heroes", desc: "Trails / Kiseki", saga: true, pats: &[" trails of ", " trails in ", " trails from ", " trails through ", " legend of heroes ", " kiseki "] },
    Cat { id: "s_dq", name: "Dragon Quest", desc: "Juegos de Dragon Quest", saga: true, pats: &[" dragon quest "] },
    Cat { id: "s_sh", name: "Silent Hill", desc: "Juegos de Silent Hill", saga: true, pats: &[" silent hill "] },
    Cat { id: "s_dmc", name: "Devil May Cry", desc: "Juegos de Devil May Cry", saga: true, pats: &[" devil may cry "] },
    Cat { id: "s_halo", name: "Halo", desc: "Juegos de Halo", saga: true, pats: &[" halo "] },
    Cat { id: "s_pokemon", name: "Pokémon", desc: "Juegos de Pokémon (también en emuladores)", saga: true, pats: &[" pokemon "] },
    Cat { id: "s_zelda", name: "Zelda", desc: "Juegos de The Legend of Zelda (también en emuladores)", saga: true, pats: &[" zelda "] },
    Cat { id: "s_mario", name: "Mario", desc: "Juegos de Mario (también en emuladores)", saga: true, pats: &[" mario "] },
    Cat { id: "s_metroid", name: "Metroid", desc: "Juegos de Metroid (también en emuladores)", saga: true, pats: &[" metroid "] },
    Cat { id: "s_crash", name: "Crash y Spyro", desc: "Juegos de Crash Bandicoot y Spyro", saga: true, pats: &[" crash bandicoot ", " crash team ", " spyro "] },
];

/// Minúsculas, sin tildes ni signos, palabras separadas por un espacio y con espacios a los lados.
pub fn norm(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    out.push(' ');
    let mut space = true;
    for ch in name.to_lowercase().chars() {
        let ch = match ch {
            'á' | 'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            c => c,
        };
        if ch.is_alphanumeric() {
            out.push(ch);
            space = false;
        } else if !space {
            out.push(' ');
            space = true;
        }
    }
    if !space {
        out.push(' ');
    }
    out
}

pub fn matches(cat: &Cat, n: &str) -> bool {
    !NO_JUEGO.iter().any(|x| n.contains(x)) && cat.pats.iter().any(|p| n.contains(p))
}

/// Todos los juegos de la cuenta: nombre normalizado → segundos jugados (el mayor si sale varias veces).
fn all_games(p: &Prog) -> BTreeMap<String, u64> {
    let mut m: BTreeMap<String, u64> = BTreeMap::new();
    let mut put = |name: &str, secs: u64| {
        let n = norm(name);
        if n.trim().is_empty() {
            return;
        }
        let e = m.entry(n).or_default();
        *e = (*e).max(secs);
    };
    if let Some(s) = &p.steam {
        for g in s.games.values() {
            put(&g.name, g.counted() * 60);
        }
    }
    for g in p.games.values() {
        put(&g.name, g.secs);
    }
    for name in p.libgames.values() {
        put(name, 0);
    }
    m
}

/// Por categoría: (juegos distintos, horas).
pub fn stats(p: &Prog) -> BTreeMap<&'static str, (u64, u64)> {
    let games = all_games(p);
    CATS.iter()
        .map(|c| {
            let (mut n, mut secs) = (0u64, 0u64);
            let mut seen = BTreeSet::new();
            for (name, s) in &games {
                if matches(c, name) && seen.insert(name) {
                    n += 1;
                    secs += s;
                }
            }
            (c.id, (n, secs / 3600))
        })
        .collect()
}

/// Nivel de medalla (0-3) de una categoría.
pub fn tier(c: &Cat, games: u64, hours: u64) -> u8 {
    let by = |steps: &[u64; 3], v: u64| steps.iter().filter(|s| v >= **s).count() as u8;
    if c.saga { by(&JUEGOS_SAGA, games) } else { by(&HORAS_GENERO, hours).max(by(&JUEGOS_GENERO, games)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres() {
        assert_eq!(norm("Persona 5 Royal™"), " persona 5 royal ");
        assert_eq!(norm("Pokémon: Edición Rubí"), " pokemon edicion rubi ");
        let persona = CATS.iter().find(|c| c.id == "s_persona").unwrap();
        assert!(matches(persona, &norm("Persona 4 Golden")));
        assert!(!matches(persona, &norm("Personal Trainer")));
        assert!(!matches(persona, &norm("Persona 5 Royal Soundtrack")));
        let rust = CATS.iter().find(|c| c.id == "g_supervivencia").unwrap();
        assert!(matches(rust, &norm("Rust")));
        assert!(!matches(rust, &norm("Rusty Lake Hotel")));
        let f1 = CATS.iter().find(|c| c.id == "g_carreras").unwrap();
        assert!(matches(f1, &norm("F1® 2021")));
    }

    #[test]
    fn saga_necesita_varios() {
        let mut p = Prog::default();
        p.libgames.insert("a".into(), "Persona 5 Royal".into());
        p.games.insert("b".into(), crate::xp::GameStat { name: "Persona 4 Golden".into(), secs: 500 * 3600, last: 0 });
        let st = stats(&p);
        let c = CATS.iter().find(|c| c.id == "s_persona").unwrap();
        assert_eq!(tier(c, st["s_persona"].0, st["s_persona"].1), 0);
        p.libgames.insert("c".into(), "Persona 3 Reload".into());
        let st = stats(&p);
        assert_eq!(tier(c, st["s_persona"].0, st["s_persona"].1), 1);
        // género: con 60 h en shooters ya hay bronce (por horas)
        p.games.insert("d".into(), crate::xp::GameStat { name: "Counter-Strike 2".into(), secs: 60 * 3600, last: 0 });
        let st = stats(&p);
        let g = CATS.iter().find(|c| c.id == "g_shooter").unwrap();
        assert_eq!(tier(g, st["g_shooter"].0, st["g_shooter"].1), 1);
    }
}
