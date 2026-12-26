//! Blocos Saltitantes: blocos com física de desenho animado ao colocar,
//! minerar e quebrar, para o Starling 0.9.3.
//!
//! Reimplementação ORIGINAL, escrita do zero para a API do Starling,
//! inspirada no comportamento do mod Fabric "Snappy Blocks" (de Profet,
//! All Rights Reserved) — sem código, ícone, textos ou assets dele; só o
//! comportamento e as opções, recriados a partir da descrição pública:
//! - Ao colocar: Twirl (o bloco GIRA uma volta e assenta, com overshoot,
//!   saltinho e hit-stop; é o padrão), Pop (surge com overshoot) ou Drop
//!   (cai de cima e quica amassando).
//! - Minerando: Pulse (incha a cada golpe), Shake (treme a cada golpe) ou
//!   Wobble (balança em loop), guiado pelo `client_break_progress` do jogo.
//! - Ao quebrar: Burst (amassa, encolhe e estoura em lascas cúbicas) ou
//!   Twirl (gira encolhendo e some), com chips do material e faíscas
//!   brancas; poucas faíscas também ao minerar.
//! - Efeito ao colocar: Bits, Poof, Shockwave ou Explosion, com força.
//! - Estilo das partículas: Pixelada (lascas quadradas do material,
//!   padrão), Cartoon (fogo cartoon animado por quadros, contido na
//!   base do bloco) ou Anime (shock elétrico azul animado por quadros,
//!   contido na base) — opção nas configurações. Nos estilos Cartoon e
//!   Anime NÃO sai partícula solta do jogo: só a animação desenhada,
//!   achatada embaixo do bloco (fumaça saindo de baixo quando ele
//!   cai/assenta), sem cobrir o giro — e, ao quebrar, as lascas
//!   cúbicas 3D do próprio bloco junto dela. Os quadros são
//!   formas billboard desenhadas por código nosso (a API não aceita
//!   sprite customizado de partícula), sempre de frente para a câmera.
//! - Presets Off/Calm/Default/Lively, intensidade 50–150%, movimento
//!   reduzido (menor, sem hit-stop, sem saltinho), velocidades e forças.
//! - Drops: um fantasma discreto de poeira marca o saltinho do item que
//!   nasce no mundo (hook `item_spawn` do servidor integrado) e a poeira
//!   do pouso; o item real não é movido (a API do cliente não deixa
//!   animar a entidade do drop nem ler a posição dela ao coletar).
//!
//! Como funciona por dentro (padrões da casa, provados no Bloco Gelatina):
//! - A cópia é o modelo texturizado de verdade do bloco, desenhado por
//!   frame com transformação afim via `draw_model_instances`, tamanho
//!   exato (escala final 1.0) e tinta do bioma. Durante colocar/minerar o
//!   bloco real some da malha (`section_visibility`; a célula de ar
//!   mirada já fica pré-escondida, então a remontagem da colocação nasce
//!   sem o bloco parado) e só a cópia girando aparece:
//!   um bloco só, sem bloco duplo nem piscar. Ao assentar, restaura com
//!   prioridade e a cópia fica uma graça curta um fio menor (0,999).
//! - Bloco-entidade (baú, cama, placa...) fica parado ao colocar/minerar
//!   (a block entity desenha por cima de qualquer esconder de malha) e só
//!   encolhe ao quebrar, quando ela já sumiu. Longe da câmera não esconde.
//! - Detecção: `client_block_changed` num servidor; `block_changed` do
//!   servidor integrado no singleplayer (por isso `side = "both"`).
//! - Partículas com sprite namespaced e fallback visível de poeira
//!   colorida: se o sprite falhar, ainda aparece alguma coisa.

use mod_api::{
    BlockChangedEvent, BlockKey, BlockState, CellVisibility, ClientBlockChangedEvent,
    ClientBreakProgressEvent, ClientHost, ClientReloadHost, ClientResourcesReloadedEvent,
    ClientTickPostEvent, CrosshairTarget, Hooks, ItemSpawnEvent, LevelHost, LightCoords, LightLayer,
    ModelInstance, ModelRef, Overlay, ParticleKey, ParticleOptions, Registrar,
    RegistrationContext, SectionVisibility, SectionVisibilityEvent, ServerHost, SettingKey,
    SettingSpec, SoundPlay, SoundSource, SubmitCustomGeometryEvent, WorldDepth, WorldLine,
    WorldQuad,
};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

const MAX_ANIMS: usize = 24;
const MAX_MINING: usize = 6;
const MAX_GHOSTS: usize = 12;
const FRAGMENTS: usize = 8;
const MAX_DIST: f64 = 24.0;
const GRACE_MS: u64 = 220;
const HIDE_DIRTY_DELAY_MS: u64 = 60;
const REMESH_SECTION_INTERVAL_MS: u64 = 90;
const REMESH_MAX_PER_SEC: usize = 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Place,
    Break,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PlaceStyle {
    Pop,
    Twirl,
    Drop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MineStyle {
    Pulse,
    Shake,
    Wobble,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BreakStyle {
    Burst,
    Twirl,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PlaceFx {
    Bits,
    Poof,
    Shockwave,
    Explosion,
    Off,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ParticleStyle {
    Pixel,
    Cartoon,
    Anime,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DropStyle {
    Hop,
    Slime,
    Tumble,
}

/// Configurações lidas do jogo. Preset e movimento reduzido viram um
/// fator de amplitude (`amp`) e os cortes de hit-stop/saltinho.
#[derive(Clone, Copy)]
struct Config {
    enabled: bool,
    /// 0=Off, 1=Calm, 2=Default, 3=Lively.
    preset: u32,
    /// Intensidade 0.5–1.5.
    intensity: f32,
    reduced: bool,
    place: bool,
    place_style: PlaceStyle,
    /// Velocidade de colocar 0.5–2.0 (maior = mais rápido).
    place_speed: f32,
    mine: bool,
    mine_style: MineStyle,
    mine_speed: f32,
    /// Força de minerar 0.5–1.5.
    mine_strength: f32,
    break_: bool,
    break_style: BreakStyle,
    break_speed: f32,
    break_strength: f32,
    chips: bool,
    sparks: bool,
    place_fx: PlaceFx,
    place_fx_strength: f32,
    cubic: bool,
    particle_style: ParticleStyle,
    drops: bool,
    drop_style: DropStyle,
    sound: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            preset: 2,
            intensity: 1.0,
            reduced: false,
            place: true,
            place_style: PlaceStyle::Twirl,
            place_speed: 1.0,
            mine: true,
            mine_style: MineStyle::Pulse,
            mine_speed: 1.0,
            mine_strength: 1.0,
            break_: true,
            break_style: BreakStyle::Burst,
            break_speed: 1.0,
            break_strength: 1.0,
            chips: true,
            sparks: true,
            place_fx: PlaceFx::Bits,
            place_fx_strength: 1.0,
            cubic: true,
            particle_style: ParticleStyle::Pixel,
            drops: true,
            drop_style: DropStyle::Hop,
            sound: true,
        }
    }
}

impl Config {
    /// Tudo desligado? (interruptor geral ou preset Off)
    fn off(&self) -> bool {
        !self.enabled || self.preset == 0
    }
    /// Calmo de verdade: preset Calm ou movimento reduzido — amplitude
    /// menor, sem hit-stop e sem saltinho.
    fn calm(&self) -> bool {
        self.preset == 1 || self.reduced
    }
    /// Fator de amplitude final.
    fn amp(&self) -> f32 {
        let preset = match self.preset {
            1 => 0.55,
            3 => 1.35,
            _ => 1.0,
        };
        let reduced = if self.reduced { 0.45 } else { 1.0 };
        (self.intensity * preset * reduced).clamp(0.05, 2.2)
    }
    fn place_ms(&self) -> f32 {
        (420.0 / self.place_speed.max(0.1)).clamp(140.0, 1200.0)
    }
    fn break_ms(&self) -> f32 {
        (380.0 / self.break_speed.max(0.1)).clamp(120.0, 1100.0)
    }
}

#[derive(Clone)]
struct Keys {
    enabled: Option<SettingKey>,
    preset: Option<SettingKey>,
    intensity: Option<SettingKey>,
    reduced: Option<SettingKey>,
    place: Option<SettingKey>,
    place_style: Option<SettingKey>,
    place_speed: Option<SettingKey>,
    mine: Option<SettingKey>,
    mine_style: Option<SettingKey>,
    mine_speed: Option<SettingKey>,
    mine_strength: Option<SettingKey>,
    break_: Option<SettingKey>,
    break_style: Option<SettingKey>,
    break_speed: Option<SettingKey>,
    break_strength: Option<SettingKey>,
    chips: Option<SettingKey>,
    sparks: Option<SettingKey>,
    place_fx: Option<SettingKey>,
    place_fx_strength: Option<SettingKey>,
    cubic: Option<SettingKey>,
    particle_style: Option<SettingKey>,
    drops: Option<SettingKey>,
    drop_style: Option<SettingKey>,
    sound: Option<SettingKey>,
    replaceable: Vec<BlockKey>,
    block_particle: ParticleKey,
    dust_particle: ParticleKey,
    spark_particle: ParticleKey,
}

#[derive(Clone, Copy)]
struct Anim {
    kind: Kind,
    pos: [i32; 3],
    state: BlockState,
    start_ms: Option<u64>,
    announced: bool,
    seed: u64,
}

#[derive(Clone)]
struct Mining {
    breaker: i32,
    pos: [i32; 3],
    state: BlockState,
    started_ms: u64,
    last_update_ms: u64,
    /// Último golpe (mudança de estágio de rachadura): o Pulse/Shake
    /// dispara daqui.
    hit_ms: u64,
    progress: i32,
    stopped: bool,
    settled_ms: Option<u64>,
    seed: u64,
}

/// Fantasma de poeira do drop que nasceu: saltinho + poeira do pouso,
/// sem tocar no item real.
#[derive(Clone, Copy)]
struct Ghost {
    pos: [f64; 3],
    start_ms: u64,
    landed: bool,
    seed: u64,
}

/// Partícula adiada (anel da shockwave, poeira de pouso das lascas).
#[derive(Clone, Copy)]
struct Delayed {
    at_ms: u64,
    pos: [f64; 3],
    kind: u8, // 0 = anel, 1 = poeira de pouso, 2 = golpe de minerar
    seed: u64,
}

/// Explosão animada por quadros (Cartoon fogo / Anime shock azul):
/// formas billboard desenhadas no render, de frente para a câmera.
#[derive(Clone, Copy)]
struct Burst {
    center: [f64; 3],
    start_ms: u64,
    style: ParticleStyle,
    scale: f32,
    dur_ms: f32,
    seed: u64,
}

#[derive(Default)]
struct Inner {
    keys: Option<Keys>,
    anims: Vec<Anim>,
    mining: Vec<Mining>,
    ghosts: Vec<Ghost>,
    bursts: Vec<Burst>,
    delayed: Vec<Delayed>,
    models: HashMap<BlockState, (Option<ModelRef>, i32)>,
    dimension: String,
    config_cache: Config,
    hidden: HashSet<[i32; 3]>,
    /// Célula de ar mirada onde o próximo bloco cairia (pos + face):
    /// pré-escondida para a remontagem da colocação já nascer sem o
    /// bloco parado, mesmo se ela rodar antes do hook de colocação.
    pre_hidden: Option<[i32; 3]>,
    remesh: RemeshBudget,
}

// ---------------------------------------------------------------------------
// Curvas (puras, testadas): toda pose de colocar termina EXATA em escala
// 1.0, giro 0 e deslocamento 0 — a cópia some sobre o bloco real sem salto.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Pose {
    sx: f32,
    sy: f32,
    sz: f32,
    yaw: f32,
    tilt_x: f32,
    tilt_z: f32,
    off: [f32; 3],
    alpha: f32,
}

impl Pose {
    const IDENTITY: Self = Self {
        sx: 1.0,
        sy: 1.0,
        sz: 1.0,
        yaw: 0.0,
        tilt_x: 0.0,
        tilt_z: 0.0,
        off: [0.0; 3],
        alpha: 1.0,
    };
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Ease-out com overshoot (passa do ponto e volta); em t=1 vale 1 exato.
fn ease_out_back(t: f32, s: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let u = t - 1.0;
    1.0 + (s + 1.0) * u * u * u + s * u * u
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Hit-stop suave: o começo anda um fio mais devagar (o bloco "segura"
/// no impacto) e compensa sem tranco — a curva é C1 (derivada contínua),
/// monotônica e fixa nos extremos, então a queda/giro não dá solavanco
/// nem a qualquer FPS. Sem hit-stop no modo calmo/reduzido.
fn hit_stop(t: f32, calm: bool) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if calm || t >= 0.35 {
        return t;
    }
    // Atraso em forma de sino²: zero em t=0 e t=0,35, derivada zero nos
    // dois extremos; no meio a velocidade cai a ~64% e volta a 100%.
    let s = (std::f32::consts::PI * t / 0.35).sin();
    t - 0.04 * s * s
}

fn place_pose(t: f32, style: PlaceStyle, amp: f32, calm: bool) -> Pose {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        return Pose::IDENTITY;
    }
    let tt = hit_stop(t, calm);
    let hop = if calm {
        0.0
    } else {
        0.13 * amp * (std::f32::consts::PI * tt).sin()
    };
    match style {
        PlaceStyle::Twirl => {
            // Uma volta inteira com overshoot: começa girado -360°,
            // passa um fio do ponto e assenta exato em 0.
            let p = ease_out_back(tt, 1.15);
            let yaw = -std::f32::consts::TAU * (1.0 - p);
            let s = 0.55 + 0.45 * ease_out_back(tt, 1.7);
            let stretch = 1.0 + 0.16 * amp * (std::f32::consts::PI * tt).sin();
            Pose {
                sx: s,
                sy: s * stretch,
                sz: s,
                yaw,
                off: [0.0, hop, 0.0],
                ..Pose::IDENTITY
            }
        }
        PlaceStyle::Pop => {
            let s = 0.25 + 0.75 * ease_out_back(tt, 2.2);
            let sy = 0.25 + 0.75 * ease_out_back(tt, 1.1);
            Pose {
                sx: s,
                sy,
                sz: s,
                off: [0.0, hop * 0.6, 0.0],
                ..Pose::IDENTITY
            }
        }
        PlaceStyle::Drop => {
            // Cai de ~0,85 bloco acelerando de leve, toca em tt=0,58 e
            // assenta com um único amasso-rebote amortecido: altura,
            // escala e centro contínuos no contato, sem tranco.
            const CONTACT: f32 = 0.58;
            if tt < CONTACT {
                let u = 1.0 - tt / CONTACT;
                Pose {
                    off: [0.0, 0.85 * u.powf(1.6) * amp.min(1.4), 0.0],
                    ..Pose::IDENTITY
                }
            } else {
                let u = (tt - CONTACT) / (1.0 - CONTACT);
                // Um ciclo só (amassa e volta), envelope (1-u)²: chega a
                // zero com derivada zero em u=1, assentando exato.
                let wob = (std::f32::consts::TAU * u).sin() * (1.0 - u) * (1.0 - u);
                Pose {
                    sx: 1.0 + 0.16 * amp * wob,
                    sy: 1.0 - 0.20 * amp * wob,
                    sz: 1.0 + 0.16 * amp * wob,
                    // O centro afunda um fio no amasso e volta, ligando a
                    // velocidade da queda ao assentamento.
                    off: [0.0, -0.035 * amp * (std::f32::consts::PI * u).sin() * (1.0 - u), 0.0],
                    ..Pose::IDENTITY
                }
            }
        }
    }
}

/// Pose minerando: `hit_age_ms` desde o último golpe, `age_ms` desde o
/// começo, `env` 1 minerando e caindo a 0 ao assentar.
fn mine_pose(
    age_ms: f32,
    hit_age_ms: f32,
    progress: i32,
    style: MineStyle,
    amp: f32,
    speed: f32,
    env: f32,
) -> Pose {
    let env = env.clamp(0.0, 1.0);
    if env <= 0.0 {
        return Pose::IDENTITY;
    }
    let a = amp * env;
    match style {
        MineStyle::Pulse => {
            // Incha a cada golpe e volta; incha um fio mais conforme a
            // rachadura avança.
            let bump = (std::f32::consts::PI * (hit_age_ms / 240.0).clamp(0.0, 1.0)).sin();
            let s = 1.0 + (0.13 * bump + 0.004 * progress.max(0) as f32) * a;
            Pose {
                sx: s,
                sy: 1.0 + 0.09 * bump * a,
                sz: s,
                ..Pose::IDENTITY
            }
        }
        MineStyle::Shake => {
            let decay = (-hit_age_ms / 130.0).exp();
            let j = decay * (hit_age_ms * 0.085 * speed).sin();
            Pose {
                tilt_z: 0.10 * a * j,
                tilt_x: 0.07 * a * decay * (hit_age_ms * 0.071 * speed + 1.3).sin(),
                off: [0.045 * a * j, 0.0, 0.03 * a * decay * (hit_age_ms * 0.09).cos()],
                ..Pose::IDENTITY
            }
        }
        MineStyle::Wobble => {
            let ph = age_ms * 0.011 * speed;
            Pose {
                tilt_z: 0.11 * a * ph.sin(),
                tilt_x: 0.08 * a * (ph * 0.83 + 0.9).sin(),
                sy: 1.0 + 0.05 * a * (ph * 2.0).sin(),
                ..Pose::IDENTITY
            }
        }
    }
}

fn break_pose(t: f32, style: BreakStyle, amp: f32) -> Pose {
    let t = t.clamp(0.0, 1.0);
    let fade = if t < 0.45 {
        1.0
    } else {
        (1.0 - (t - 0.45) / 0.4).clamp(0.0, 1.0)
    };
    match style {
        BreakStyle::Burst => {
            // Amassa (achata e espalha) e encolhe até sumir no drop.
            let squash = (std::f32::consts::PI * t.min(0.55) / 0.55).sin();
            let shrink = 1.0 - 0.85 * smoothstep((t - 0.25) / 0.75);
            Pose {
                sx: shrink * (1.0 + 0.30 * amp * squash),
                sy: shrink * (1.0 - 0.45 * amp * squash),
                sz: shrink * (1.0 + 0.30 * amp * squash),
                off: [0.0, -0.22 * t * t, 0.0],
                alpha: fade,
                ..Pose::IDENTITY
            }
        }
        BreakStyle::Twirl => {
            // Gira uma volta e meia encolhendo, com um saltinho.
            let s = (1.0 - 0.9 * t * t).max(0.05);
            Pose {
                sx: s,
                sy: s,
                sz: s,
                yaw: std::f32::consts::TAU * 1.5 * t * t * amp.min(1.3),
                off: [0.0, 0.30 * (std::f32::consts::PI * t).sin() - 0.25 * t * t, 0.0],
                alpha: fade,
                ..Pose::IDENTITY
            }
        }
    }
}

/// Altura do saltinho do fantasma do drop em `t` (0..=1), por estilo.
fn ghost_hop(t: f32, style: DropStyle, amp: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match style {
        DropStyle::Hop => 0.45 * amp * (std::f32::consts::PI * t).sin(),
        // Slime: sobe menos e quica duas vezes menor no fim.
        DropStyle::Slime => {
            if t < 0.6 {
                0.30 * amp * (std::f32::consts::PI * t / 0.6).sin()
            } else {
                0.12 * amp * (std::f32::consts::PI * (t - 0.6) / 0.4).sin()
            }
        }
        DropStyle::Tumble => 0.35 * amp * (std::f32::consts::PI * t).sin(),
    }
}

// ---------------------------------------------------------------------------
// Matriz 3x3 da pose (giro Y, inclinações, escala), em volta do centro.
// ---------------------------------------------------------------------------

type Mat3 = [[f32; 3]; 3];
const IDENTITY_MAT: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn mat_mul(a: Mat3, b: Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    out
}

fn mat_vec(m: Mat3, v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn rot_y(a: f32) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}
fn rot_x(a: f32) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}
fn rot_z(a: f32) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

impl Pose {
    fn matrix(&self) -> Mat3 {
        let scale = [
            [self.sx, 0.0, 0.0],
            [0.0, self.sy, 0.0],
            [0.0, 0.0, self.sz],
        ];
        mat_mul(
            rot_y(self.yaw),
            mat_mul(rot_z(self.tilt_z), mat_mul(rot_x(self.tilt_x), scale)),
        )
    }
}

/// Transformação 3x4 que aplica a matriz em volta do centro do bloco.
fn instance_transform(matrix: Mat3, offset: [f32; 3]) -> [f32; 12] {
    let mc = mat_vec(matrix, [0.5, 0.5, 0.5]);
    [
        matrix[0][0],
        matrix[0][1],
        matrix[0][2],
        0.5 - mc[0] + offset[0],
        matrix[1][0],
        matrix[1][1],
        matrix[1][2],
        0.5 - mc[1] + offset[1],
        matrix[2][0],
        matrix[2][1],
        matrix[2][2],
        0.5 - mc[2] + offset[2],
    ]
}

/// A parceira de uma peça de várias partes gira em volta do centro da
/// principal, como peça única.
fn instance_transform_pivot(matrix: Mat3, offset: [f32; 3], delta: [i32; 3]) -> [f32; 12] {
    let d = [delta[0] as f32, delta[1] as f32, delta[2] as f32];
    let m = mat_vec(matrix, [d[0] - 0.5, d[1] - 0.5, d[2] - 0.5]);
    [
        matrix[0][0],
        matrix[0][1],
        matrix[0][2],
        0.5 - d[0] + m[0] + offset[0],
        matrix[1][0],
        matrix[1][1],
        matrix[1][2],
        0.5 - d[1] + m[1] + offset[1],
        matrix[2][0],
        matrix[2][1],
        matrix[2][2],
        0.5 - d[2] + m[2] + offset[2],
    ]
}

fn hash64(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn rand01(h: u64, shift: u32) -> f32 {
    ((h >> shift) & 0xFFFF) as f32 / 65535.0
}

fn anim_seed(pos: [i32; 3], state: BlockState, kind: Kind) -> u64 {
    let mut seed = (pos[0] as i64 as u64).wrapping_mul(0xA24B_AED4_963E_E407);
    seed ^= (pos[1] as i64 as u64).wrapping_mul(0x9FB2_1C65_1E98_DF25);
    seed ^= (pos[2] as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    seed ^= u64::from(state.ordinal()).wrapping_mul(0x1656_6679_19E3_779F);
    if kind == Kind::Break {
        seed ^= 0xB529_7A4D_3A5C_1E6F;
    }
    hash64(seed)
}

/// Luz da cópia animada: o maior valor entre a célula e as seis vizinhas,
/// por canal. Amostrar só a célula escurecia a cópia (a "sombra" do
/// vídeo): com o bloco opaco já colocado, a luz guardada dentro dele é
/// baixa, enquanto o bloco assentado é iluminado pela luz das células ao
/// redor. Com o máximo dos vizinhos a cor fica a do bloco final, constante
/// do começo ao fim da animação, sem salto ao assentar.
fn brightest_light(samples: &[(i32, i32)]) -> LightCoords {
    let (mut block, mut sky) = (0_i32, 0_i32);
    for &(b, s) in samples {
        block = block.max(b);
        sky = sky.max(s);
    }
    LightCoords::new(block.clamp(0, 15) as u8, sky.clamp(0, 15) as u8)
        .unwrap_or(LightCoords::FULL_BRIGHT)
}

const LIGHT_OFFSETS: [[i32; 3]; 7] = [
    [0, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [1, 0, 0],
    [-1, 0, 0],
    [0, 0, 1],
    [0, 0, -1],
];

fn classify_flags(old_replaceable: bool, new_replaceable: bool) -> Option<Kind> {
    match (old_replaceable, new_replaceable) {
        (true, false) => Some(Kind::Place),
        (false, true) => Some(Kind::Break),
        _ => None,
    }
}

/// Corpo desenhado pela block entity: parado ao colocar/minerar (um bloco
/// só), encolhe ao quebrar.
fn be_rendered(state: &str) -> bool {
    let id = state.split('[').next().unwrap_or(state);
    id.ends_with("chest")
        || id.ends_with("_bed")
        || id.ends_with("_shulker_box")
        || id.ends_with("_sign")
        || id.ends_with("_banner")
        || id.ends_with("_skull")
        || id.ends_with("_head")
        || matches!(
            id,
            "minecraft:shulker_box"
                | "minecraft:bell"
                | "minecraft:conduit"
                | "minecraft:enchanting_table"
                | "minecraft:lectern"
                | "minecraft:decorated_pot"
                | "minecraft:campfire"
                | "minecraft:soul_campfire"
        )
}

/// A outra parte de porta/planta alta/cama/baú duplo, pelo estado em texto.
fn partner_delta(state: &str) -> Option<[i32; 3]> {
    let (id, props) = match state.split_once('[') {
        Some((id, rest)) => (id, rest.trim_end_matches(']')),
        None => (state, ""),
    };
    let prop = |name: &str| {
        props
            .split(',')
            .find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == name).map(|(_, v)| v))
    };
    let tall = id.ends_with("_door")
        || matches!(
            id,
            "minecraft:tall_grass"
                | "minecraft:large_fern"
                | "minecraft:tall_seagrass"
                | "minecraft:sunflower"
                | "minecraft:lilac"
                | "minecraft:rose_bush"
                | "minecraft:peony"
                | "minecraft:pitcher_plant"
        );
    if tall {
        return match prop("half") {
            Some("lower") => Some([0, 1, 0]),
            Some("upper") => Some([0, -1, 0]),
            _ => None,
        };
    }
    if id.ends_with("_bed") {
        let facing = match prop("facing") {
            Some("north") => [0, 0, -1],
            Some("south") => [0, 0, 1],
            Some("west") => [-1, 0, 0],
            Some("east") => [1, 0, 0],
            _ => return None,
        };
        return match prop("part") {
            Some("foot") => Some(facing),
            Some("head") => Some([-facing[0], 0, -facing[2]]),
            _ => None,
        };
    }
    if id == "minecraft:chest" || id == "minecraft:trapped_chest" {
        let side = match prop("facing") {
            Some("north") => [1, 0, 0],
            Some("south") => [-1, 0, 0],
            Some("west") => [0, 0, -1],
            Some("east") => [0, 0, 1],
            _ => return None,
        };
        return match prop("type") {
            Some("left") => Some(side),
            Some("right") => Some([-side[0], 0, -side[2]]),
            _ => None,
        };
    }
    None
}

fn is_secondary_part(state: &str) -> bool {
    state.contains("half=upper") || state.contains("part=head")
}

fn section_of(pos: [i32; 3]) -> [i32; 3] {
    [pos[0].div_euclid(16), pos[1].div_euclid(16), pos[2].div_euclid(16)]
}

fn sections_around(pos: [i32; 3]) -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    for x in [pos[0] - 1, pos[0] + 1] {
        for y in [pos[1] - 1, pos[1] + 1] {
            for z in [pos[2] - 1, pos[2] + 1] {
                let section = section_of([x, y, z]);
                if !out.contains(&section) {
                    out.push(section);
                }
            }
        }
    }
    out
}

/// Remontagens de seção coalescidas, com intervalo por seção e teto por
/// segundo; restaurar passa na frente.
#[derive(Default)]
struct RemeshBudget {
    pending: HashMap<[i32; 3], (Option<u64>, bool)>,
    last_sent: HashMap<[i32; 3], u64>,
    sent_log: Vec<u64>,
}

impl RemeshBudget {
    fn request_cell(&mut self, pos: [i32; 3], priority: bool) {
        for section in sections_around(pos) {
            let entry = self.pending.entry(section).or_insert((None, false));
            entry.1 |= priority;
        }
    }
    fn take_ready(&mut self, now: u64) -> Vec<[i32; 3]> {
        for (ready_at, priority) in self.pending.values_mut() {
            if ready_at.is_none() {
                *ready_at = Some(if *priority { now } else { now + HIDE_DIRTY_DELAY_MS });
            }
        }
        self.sent_log.retain(|&at| now.saturating_sub(at) < 1000);
        let mut ready: Vec<([i32; 3], bool)> = self
            .pending
            .iter()
            .filter(|(section, (ready_at, priority))| {
                ready_at.is_some_and(|at| now >= at)
                    && (*priority
                        || self
                            .last_sent
                            .get(*section)
                            .is_none_or(|&at| {
                                now.saturating_sub(at) >= REMESH_SECTION_INTERVAL_MS
                            }))
            })
            .map(|(section, (_, priority))| (*section, *priority))
            .collect();
        ready.sort_by_key(|(section, priority)| (!priority, *section));
        let mut out = Vec::new();
        for (section, priority) in ready {
            if !priority && self.sent_log.len() >= REMESH_MAX_PER_SEC {
                continue;
            }
            self.pending.remove(&section);
            self.last_sent.insert(section, now);
            if !priority {
                self.sent_log.push(now);
            }
            out.push(section);
        }
        self.last_sent.retain(|_, &mut at| now.saturating_sub(at) < 10_000);
        out
    }
}

impl Inner {
    fn enqueue(&mut self, kind: Kind, pos: [i32; 3], state: BlockState) {
        // Colocar/quebrar/colocar rápido: a animação nova substitui a
        // velha na mesma posição, sem empilhar cópias.
        self.anims.retain(|a| a.pos != pos);
        // Colocou: a célula entra já escondida, para a remontagem que o
        // jogo faz pela colocação já nascer sem o bloco rígido — a cópia
        // girando é o único bloco desde o primeiro frame.
        if kind == Kind::Place && self.config_cache.place && !self.config_cache.off() {
            self.hidden.insert(pos);
            // Esconder é prioridade: sem espera de coalescer, senão a
            // remontagem chega depois do giro e o bloco parado aparece
            // junto da cópia (vídeo do Artur, 2026-12-25).
            self.remesh.request_cell(pos, true);
        }
        if self.anims.len() >= MAX_ANIMS {
            self.anims.remove(0);
        }
        self.anims.push(Anim {
            kind,
            pos,
            state,
            start_ms: None,
            announced: false,
            seed: anim_seed(pos, state, kind),
        });
    }
}

/// Envelope do assentamento ao soltar a mineração: `None` enquanto deve
/// continuar (minerando ou keep-alive curto), senão 1→0 em ~300 ms.
fn mining_env(stopped: bool, silence_ms: f32) -> Option<f32> {
    let wait = if stopped { 250.0 } else { 1600.0 };
    if silence_ms <= wait {
        return None;
    }
    let t = (silence_ms - wait) / 300.0;
    Some(if t >= 1.0 { 0.0 } else { 1.0 - smoothstep(t) })
}

/// Sincroniza as células escondidas com o que anima agora (perto da
/// câmera, sem block entity, parceira junto). Quem sai restaura com
/// prioridade.
fn sync_hidden(
    inner: &mut Inner,
    host: &dyn ClientHost,
    keys: &Keys,
    config: &Config,
    now: u64,
    cam: Option<[f64; 3]>,
) {
    let level = host.level(&inner.dimension);
    let mut desired: HashSet<[i32; 3]> = HashSet::new();
    let near = |pos: [i32; 3]| {
        cam.is_some_and(|cam| {
            let d = [
                f64::from(pos[0]) + 0.5 - cam[0],
                f64::from(pos[1]) + 0.5 - cam[1],
                f64::from(pos[2]) + 0.5 - cam[2],
            ];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= MAX_DIST - 2.0
        })
    };
    let mut want = |pos: [i32; 3], state: BlockState, desired: &mut HashSet<[i32; 3]>| {
        if !near(pos) {
            return;
        }
        let text = host.block_state_string(state).unwrap_or_default();
        if be_rendered(&text) {
            return;
        }
        desired.insert(pos);
        if let Some(delta) = partner_delta(&text) {
            let ppos = [pos[0] + delta[0], pos[1] + delta[1], pos[2] + delta[2]];
            let partner_there = level
                .and_then(|level| level.block_state(host, ppos))
                .is_some_and(|st| st.block() == state.block());
            if partner_there {
                desired.insert(ppos);
            }
        }
    };
    if !config.off() && config.place {
        for anim in &inner.anims {
            if anim.kind != Kind::Place {
                continue;
            }
            let age = anim
                .start_ms
                .map(|start| now.saturating_sub(start) as f32)
                .unwrap_or(0.0);
            if age < config.place_ms() {
                want(anim.pos, anim.state, &mut desired);
            }
        }
    }
    if !config.off() && config.mine {
        for m in &inner.mining {
            if m.settled_ms.is_some() {
                continue;
            }
            let silence = now.saturating_sub(m.last_update_ms) as f32;
            if mining_env(m.stopped, silence) == Some(0.0) {
                continue;
            }
            want(m.pos, m.state, &mut desired);
        }
    }
    // Pré-esconde a célula de ar onde o bloco mirado cairia: quando ele
    // for colocado, a remontagem do jogo já nasce sem o bloco parado e
    // só a cópia girando aparece, sem depender da ordem dos hooks. Só
    // ar: planta/água na célula não some antes da hora. Sair da mira
    // não pede remontagem (ar escondido desenha igual a ar).
    inner.pre_hidden = None;
    if !config.off() && config.place {
        if let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target() {
            let cell = [pos.x + hit.face[0], pos.y + hit.face[1], pos.z + hit.face[2]];
            let is_air = level
                .and_then(|level| level.block_state(host, cell))
                .is_some_and(|st| {
                    keys.replaceable.get(..3).is_some_and(|air| air.contains(&st.block()))
                });
            if is_air && near(cell) {
                inner.pre_hidden = Some(cell);
                desired.insert(cell);
            }
        }
    }
    for pos in desired.difference(&inner.hidden) {
        // Pré-escondida não pede remontagem: ela só precisa estar no
        // conjunto quando a colocação remontar a seção.
        if Some(*pos) != inner.pre_hidden {
            inner.remesh.request_cell(*pos, true);
        }
    }
    for pos in inner.hidden.difference(&desired) {
        inner.remesh.request_cell(*pos, true);
    }
    inner.hidden = desired;
}

fn read_config(keys: &Keys, host: &dyn ClientHost) -> Config {
    let d = Config::default();
    let range = |key: Option<SettingKey>, fallback: f32, lo: f32, hi: f32| {
        key.and_then(|k| host.setting_f64(k).ok())
            .map(|v| v as f32)
            .unwrap_or(fallback)
            .clamp(lo, hi)
    };
    let toggle = |key: Option<SettingKey>, fallback: bool| {
        key.and_then(|k| host.setting_bool(k).ok()).unwrap_or(fallback)
    };
    let choice = |key: Option<SettingKey>, fallback: u32| {
        key.and_then(|k| host.setting_choice(k).ok()).unwrap_or(fallback)
    };
    Config {
        enabled: toggle(keys.enabled, d.enabled),
        preset: choice(keys.preset, d.preset).min(3),
        intensity: range(keys.intensity, d.intensity, 0.5, 1.5),
        reduced: toggle(keys.reduced, d.reduced),
        place: toggle(keys.place, d.place),
        place_style: match choice(keys.place_style, 1) {
            0 => PlaceStyle::Pop,
            2 => PlaceStyle::Drop,
            _ => PlaceStyle::Twirl,
        },
        place_speed: range(keys.place_speed, d.place_speed, 0.5, 2.0),
        mine: toggle(keys.mine, d.mine),
        mine_style: match choice(keys.mine_style, 0) {
            1 => MineStyle::Shake,
            2 => MineStyle::Wobble,
            _ => MineStyle::Pulse,
        },
        mine_speed: range(keys.mine_speed, d.mine_speed, 0.5, 2.0),
        mine_strength: range(keys.mine_strength, d.mine_strength, 0.5, 1.5),
        break_: toggle(keys.break_, d.break_),
        break_style: match choice(keys.break_style, 0) {
            1 => BreakStyle::Twirl,
            _ => BreakStyle::Burst,
        },
        break_speed: range(keys.break_speed, d.break_speed, 0.5, 2.0),
        break_strength: range(keys.break_strength, d.break_strength, 0.5, 1.5),
        chips: toggle(keys.chips, d.chips),
        sparks: toggle(keys.sparks, d.sparks),
        place_fx: match choice(keys.place_fx, 0) {
            1 => PlaceFx::Poof,
            2 => PlaceFx::Shockwave,
            3 => PlaceFx::Explosion,
            4 => PlaceFx::Off,
            _ => PlaceFx::Bits,
        },
        place_fx_strength: range(keys.place_fx_strength, d.place_fx_strength, 0.5, 2.0),
        cubic: toggle(keys.cubic, d.cubic),
        particle_style: match choice(keys.particle_style, 0) {
            1 => ParticleStyle::Cartoon,
            2 => ParticleStyle::Anime,
            _ => ParticleStyle::Pixel,
        },
        drops: toggle(keys.drops, d.drops),
        drop_style: match choice(keys.drop_style, 0) {
            1 => DropStyle::Slime,
            2 => DropStyle::Tumble,
            _ => DropStyle::Hop,
        },
        sound: toggle(keys.sound, d.sound),
    }
}

#[derive(Default)]
struct Mod {
    inner: Mutex<Inner>,
}

impl Mod {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        // Cliente e servidor integrado podem registrar: a segunda vez é
        // recusada, então guarda idempotente.
        if self.lock().keys.is_some() {
            return;
        }
        let range = |r: &mut dyn Registrar, id: &str, lo: f64, hi: f64, step: f64, default: f64| {
            r.register_setting(
                SettingSpec::range(id, &format!("blocos_saltitantes.setting.{id}"), lo, hi, step, default)
                    .tooltip(&format!("blocos_saltitantes.setting.{id}.tooltip")),
            )
            .ok()
        };
        let toggle = |r: &mut dyn Registrar, id: &str, default: bool| {
            r.register_setting(
                SettingSpec::toggle(id, &format!("blocos_saltitantes.setting.{id}"), default)
                    .tooltip(&format!("blocos_saltitantes.setting.{id}.tooltip")),
            )
            .ok()
        };
        let choice = |r: &mut dyn Registrar, id: &str, options: &[&str], default: usize| {
            let labels: Vec<String> = options
                .iter()
                .map(|o| format!("blocos_saltitantes.option.{o}"))
                .collect();
            r.register_setting(
                SettingSpec::choice(id, &format!("blocos_saltitantes.setting.{id}"), labels, default)
                    .tooltip(&format!("blocos_saltitantes.setting.{id}.tooltip")),
            )
            .ok()
        };
        let d = Config::default();
        let f = |v: f32| f64::from(v);
        let enabled = toggle(r, "enabled", d.enabled);
        let preset = choice(r, "preset", &["off", "calm", "default", "lively"], 2);
        let intensity = range(r, "intensity", 0.5, 1.5, 0.05, f(d.intensity));
        let reduced = toggle(r, "reduced", d.reduced);
        let place = toggle(r, "place", d.place);
        let place_style = choice(r, "place_style", &["pop", "twirl", "drop"], 1);
        let place_speed = range(r, "place_speed", 0.5, 2.0, 0.1, f(d.place_speed));
        let mine = toggle(r, "mine", d.mine);
        let mine_style = choice(r, "mine_style", &["pulse", "shake", "wobble"], 0);
        let mine_speed = range(r, "mine_speed", 0.5, 2.0, 0.1, f(d.mine_speed));
        let mine_strength = range(r, "mine_strength", 0.5, 1.5, 0.05, f(d.mine_strength));
        let break_ = toggle(r, "break", d.break_);
        let break_style = choice(r, "break_style", &["burst", "twirl"], 0);
        let break_speed = range(r, "break_speed", 0.5, 2.0, 0.1, f(d.break_speed));
        let break_strength = range(r, "break_strength", 0.5, 1.5, 0.05, f(d.break_strength));
        let chips = toggle(r, "chips", d.chips);
        let sparks = toggle(r, "sparks", d.sparks);
        let place_fx = choice(
            r,
            "place_fx",
            &["bits", "poof", "shockwave", "explosion", "off"],
            0,
        );
        let place_fx_strength = range(r, "place_fx_strength", 0.5, 2.0, 0.1, f(d.place_fx_strength));
        let cubic = toggle(r, "cubic", d.cubic);
        let particle_style = choice(r, "particle_style", &["pixel", "cartoon", "anime"], 0);
        let drops = toggle(r, "drops", d.drops);
        let drop_style = choice(r, "drop_style", &["hop", "slime", "tumble"], 0);
        let sound = toggle(r, "sound", d.sound);
        let replaceable = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:lava",
            "minecraft:short_grass",
            "minecraft:tall_grass",
            "minecraft:fern",
            "minecraft:large_fern",
            "minecraft:dead_bush",
            "minecraft:bush",
            "minecraft:firefly_bush",
            "minecraft:snow",
            "minecraft:fire",
            "minecraft:soul_fire",
            "minecraft:light",
            "minecraft:structure_void",
            "minecraft:bubble_column",
            "minecraft:seagrass",
            "minecraft:tall_seagrass",
            "minecraft:kelp",
            "minecraft:kelp_plant",
            "minecraft:glow_lichen",
            "minecraft:hanging_roots",
            "minecraft:vine",
        ]
        .iter()
        .map(|id| r.block_key(id))
        .collect();
        self.lock().keys = Some(Keys {
            enabled,
            preset,
            intensity,
            reduced,
            place,
            place_style,
            place_speed,
            mine,
            mine_style,
            mine_speed,
            mine_strength,
            break_,
            break_style,
            break_speed,
            break_strength,
            chips,
            sparks,
            place_fx,
            place_fx_strength,
            cubic,
            particle_style,
            drops,
            drop_style,
            sound,
            replaceable,
            block_particle: r.particle_key("minecraft:block"),
            dust_particle: r.particle_key("minecraft:dust"),
            spark_particle: r.particle_key("minecraft:end_rod"),
        });
    }

    fn client_block_changed(&self, _host: &dyn ClientHost, event: &mut ClientBlockChangedEvent<'_>) {
        let mut inner = self.lock();
        let Some(keys) = &inner.keys else { return };
        let Some(kind) = classify_flags(
            keys.replaceable.contains(&event.old.block()),
            keys.replaceable.contains(&event.new.block()),
        ) else {
            return;
        };
        let state = match kind {
            Kind::Place => event.new,
            Kind::Break => event.old,
        };
        inner.enqueue(kind, [event.pos.x, event.pos.y, event.pos.z], state);
    }

    /// Singleplayer/LAN: quem avisa é o servidor integrado.
    fn block_changed(&self, _level: &dyn LevelHost, event: &mut BlockChangedEvent) {
        let mut inner = self.lock();
        let Some(keys) = &inner.keys else { return };
        let Some(kind) = classify_flags(
            keys.replaceable.contains(&event.old.block()),
            keys.replaceable.contains(&event.new.block()),
        ) else {
            return;
        };
        let state = match kind {
            Kind::Place => event.new,
            Kind::Break => event.old,
        };
        inner.enqueue(kind, [event.pos.x, event.pos.y, event.pos.z], state);
    }

    /// Mineração em andamento: cada mudança de estágio é um golpe
    /// (Pulse/Shake disparam daí); progresso fora de 0..=9 é parou/quebrou.
    fn client_break_progress(&self, host: &dyn ClientHost, event: &mut ClientBreakProgressEvent<'_>) {
        let keys = match self.lock().keys.clone() {
            Some(keys) => keys,
            None => return,
        };
        let config = read_config(&keys, host);
        if config.off() || !config.mine {
            self.lock().mining.clear();
            return;
        }
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let now = host.millis();
        let level = host.level(event.dimension);
        let state = level.and_then(|level| level.block_state(host, pos));
        if (0..=9).contains(&event.progress) {
            let Some(state) = state else { return };
            if keys.replaceable.contains(&state.block()) {
                return;
            }
            let mut inner = self.lock();
            if !inner.dimension.is_empty() && inner.dimension != event.dimension {
                return;
            }
            for m in &mut inner.mining {
                if m.breaker == event.breaker && m.pos != pos && !m.stopped {
                    m.stopped = true;
                    m.last_update_ms = now;
                }
            }
            // Esconde já: a cópia é o único bloco enquanto minera.
            inner.hidden.insert(pos);
            inner.remesh.request_cell(pos, true);
            let center = [
                f64::from(pos[0]) + 0.5,
                f64::from(pos[1]) + 0.5,
                f64::from(pos[2]) + 0.5,
            ];
            if let Some(idx) = inner.mining.iter().position(|m| m.pos == pos) {
                let is_hit = event.progress != inner.mining[idx].progress;
                if is_hit && config.sparks && inner.delayed.len() < 32 {
                    let seed = inner.mining[idx].seed ^ u64::from(event.progress as u32);
                    inner.delayed.push(Delayed {
                        at_ms: now,
                        pos: center,
                        kind: 2,
                        seed,
                    });
                }
                let m = &mut inner.mining[idx];
                if is_hit {
                    m.hit_ms = now;
                }
                m.breaker = event.breaker;
                m.state = state;
                m.progress = event.progress;
                m.last_update_ms = now;
                m.stopped = false;
                m.settled_ms = None;
            } else {
                if inner.mining.len() >= MAX_MINING {
                    let idx = inner.mining.iter().position(|m| m.stopped).unwrap_or(0);
                    inner.mining.remove(idx);
                }
                if config.sparks && inner.delayed.len() < 32 {
                    inner.delayed.push(Delayed {
                        at_ms: now,
                        pos: center,
                        kind: 2,
                        seed: anim_seed(pos, state, Kind::Break),
                    });
                }
                inner.mining.push(Mining {
                    breaker: event.breaker,
                    pos,
                    state,
                    started_ms: now,
                    last_update_ms: now,
                    hit_ms: now,
                    progress: event.progress,
                    stopped: false,
                    settled_ms: None,
                    seed: anim_seed(pos, state, Kind::Break)
                        ^ (i64::from(event.breaker) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
                });
            }
        } else {
            let broken = match state {
                Some(state) => keys.replaceable.contains(&state.block()),
                None => true,
            };
            let mut inner = self.lock();
            if broken {
                inner.mining.retain(|m| !(m.breaker == event.breaker && m.pos == pos));
            } else if let Some(m) = inner
                .mining
                .iter_mut()
                .find(|m| m.breaker == event.breaker && m.pos == pos)
            {
                m.stopped = true;
                m.last_update_ms = now;
            }
        }
    }

    /// Um drop nasceu no mundo (servidor integrado): fantasma de poeira
    /// do saltinho e do pouso, sem mover o item real.
    fn item_spawn(&self, _host: &mut dyn ServerHost, event: &mut ItemSpawnEvent) {
        let mut inner = self.lock();
        if inner.keys.is_none() || inner.config_cache.off() || !inner.config_cache.drops {
            return;
        }
        if inner.ghosts.len() >= MAX_GHOSTS {
            inner.ghosts.remove(0);
        }
        inner.ghosts.push(Ghost {
            pos: event.pos,
            start_ms: 0,
            landed: false,
            seed: hash64((event.entity as u64) ^ ((event.pos[0] * 100.0) as i64 as u64)),
        });
    }

    fn section_visibility(
        &self,
        _host: &dyn ClientHost,
        event: &mut SectionVisibilityEvent<'_>,
    ) -> Option<SectionVisibility> {
        let inner = self.lock();
        if inner.hidden.is_empty() {
            return None;
        }
        let origin = event.input.origin;
        let section = section_of(origin);
        let mut cells = Vec::new();
        for pos in &inner.hidden {
            if section_of(*pos) == section {
                cells.push(CellVisibility::hidden([
                    (pos[0] - origin[0]) as u8,
                    (pos[1] - origin[1]) as u8,
                    (pos[2] - origin[2]) as u8,
                ]));
            }
        }
        if cells.is_empty() {
            None
        } else {
            SectionVisibility::keep(cells).ok()
        }
    }

    fn client_resources_reloaded(
        &self,
        _context: &dyn ClientReloadHost,
        _event: &mut ClientResourcesReloadedEvent,
    ) {
        self.lock().models.clear();
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        let keys = match self.lock().keys.clone() {
            Some(keys) => keys,
            None => return,
        };
        let config = read_config(&keys, host);
        let now = host.millis();
        let camera = host.camera();
        {
            let mut inner = self.lock();
            inner.config_cache = config;
            if let Some(camera) = &camera {
                if inner.dimension != camera.dimension {
                    inner.anims.clear();
                    inner.mining.clear();
                    inner.ghosts.clear();
                    let hidden: Vec<[i32; 3]> = inner.hidden.drain().collect();
                    for pos in hidden {
                        inner.remesh.request_cell(pos, true);
                    }
                    inner.dimension = camera.dimension.clone();
                }
            }
            sync_hidden(&mut inner, host, &keys, &config, now, camera.as_ref().map(|c| c.position));
        }
        let sections = self.lock().remesh.take_ready(now);
        for section in sections {
            host.set_section_dirty(section, false);
        }
        if !host.playing() || config.off() {
            return;
        }
        // Anúncios: som, chips, faíscas e efeito ao colocar.
        let pending: Vec<Anim> = {
            let mut inner = self.lock();
            let mut pending = Vec::new();
            for anim in &mut inner.anims {
                if anim.start_ms.is_none() {
                    anim.start_ms = Some(now);
                }
                if !anim.announced {
                    anim.announced = true;
                    pending.push(*anim);
                }
            }
            pending
        };
        let Some(camera) = camera else { return };
        for anim in pending {
            let center = [
                f64::from(anim.pos[0]) + 0.5,
                f64::from(anim.pos[1]) + 0.5,
                f64::from(anim.pos[2]) + 0.5,
            ];
            if dist(center, camera.position) > MAX_DIST {
                continue;
            }
            let enabled = match anim.kind {
                Kind::Place => config.place,
                Kind::Break => config.break_,
            };
            if !enabled {
                continue;
            }
            if config.sound {
                let pitch = match anim.kind {
                    Kind::Place => 1.5 + 0.3 * rand01(anim.seed, 0),
                    Kind::Break => 0.8 + 0.25 * rand01(anim.seed, 0),
                };
                let sound = SoundPlay::at(
                    "minecraft:entity.slime.squish_small",
                    SoundSource::Blocks,
                    center,
                )
                .with_volume(0.3)
                .with_pitch(pitch);
                host.play_local_sound(&sound, 0);
            }
            // Cartoon/Anime: a explosão é a animação em quadros
            // desenhada no render (sem partículas soltas do jogo).
            if config.particle_style != ParticleStyle::Pixel {
                let fx_off = anim.kind == Kind::Place && config.place_fx == PlaceFx::Off;
                if !fx_off {
                    // Meio-termo (v0.1.7): maior que a v0.1.6 discreta
                    // demais, bem menor que a v0.1.5 gigante — mora na
                    // base e nunca cobre o giro/queda.
                    let base = match anim.kind {
                        Kind::Place => match config.place_fx {
                            PlaceFx::Poof => 0.7,
                            PlaceFx::Explosion => 1.15,
                            PlaceFx::Shockwave => 1.0,
                            _ => 0.88,
                        },
                        Kind::Break => 1.0 * config.break_strength,
                    };
                    let mut inner = self.lock();
                    if inner.bursts.len() >= 16 {
                        inner.bursts.remove(0);
                    }
                    inner.bursts.push(Burst {
                        center,
                        start_ms: now,
                        style: config.particle_style,
                        scale: base * config.amp() * config.place_fx_strength.max(0.5),
                        dur_ms: if anim.kind == Kind::Break { 820.0 } else { 680.0 },
                        seed: anim.seed,
                    });
                }
            }
            match anim.kind {
                Kind::Place => emit_place_fx(host, &keys, &config, &anim, now, &mut self.lock().delayed),
                Kind::Break => {
                    // Cartoon/Anime: SÓ a animação em quadros na base;
                    // nenhuma partícula solta do jogo (v0.1.6).
                    if config.particle_style == ParticleStyle::Pixel {
                        if config.chips {
                            let n = (26.0 * config.break_strength * config.amp()).round() as usize;
                            emit_chips(host, &keys, anim.state, anim.pos, anim.seed, n.clamp(6, 44), config.particle_style);
                        }
                        if config.sparks {
                            emit_sparks(host, &keys, center, anim.seed, 10, config.particle_style);
                        }
                        // Poeira do pouso das lascas cúbicas.
                        if config.cubic {
                            let mut inner = self.lock();
                            if inner.delayed.len() < 32 {
                                inner.delayed.push(Delayed {
                                    at_ms: now + (config.break_ms() * 0.8) as u64,
                                    pos: [center[0], center[1] - 0.45, center[2]],
                                    kind: 1,
                                    seed: anim.seed,
                                });
                            }
                        }
                    }
                }
            }
        }
        // Partículas adiadas vencidas.
        let due: Vec<Delayed> = {
            let mut inner = self.lock();
            let mut due = Vec::new();
            inner.delayed.retain(|d| {
                if now >= d.at_ms {
                    due.push(*d);
                    false
                } else {
                    true
                }
            });
            due
        };
        for d in due {
            if dist(d.pos, camera.position) > MAX_DIST {
                continue;
            }
            // Emissões soltas adiadas só existem no estilo Pixelada;
            // em Cartoon/Anime nada de partícula do jogo (v0.1.6).
            match d.kind {
                0 | 1 if config.particle_style != ParticleStyle::Pixel => {}
                0 => emit_ring(host, &keys, d.pos, 0.95, 18, config.particle_style),
                1 => emit_landing_dust(host, &keys, d.pos, d.seed, config.particle_style),
                _ => {
                    if config.particle_style == ParticleStyle::Pixel {
                        emit_sparks(host, &keys, d.pos, d.seed, 3, config.particle_style);
                    } else {
                        let mut inner = self.lock();
                        if inner.bursts.len() >= 16 {
                            inner.bursts.remove(0);
                        }
                        inner.bursts.push(Burst {
                            center: d.pos,
                            start_ms: now,
                            style: config.particle_style,
                            scale: 0.44 * config.amp(),
                            dur_ms: 380.0,
                            seed: d.seed,
                        });
                    }
                }
            }
        }
        // Fantasma dos drops: poeira no arco do saltinho + pouso.
        // Só no Pixelada — Cartoon/Anime não emitem partícula solta.
        if config.drops && config.particle_style == ParticleStyle::Pixel {
            let ghosts: Vec<Ghost> = {
                let mut inner = self.lock();
                for g in &mut inner.ghosts {
                    if g.start_ms == 0 {
                        g.start_ms = now;
                    }
                }
                inner.ghosts.retain(|g| now.saturating_sub(g.start_ms) < 700);
                inner.ghosts.clone()
            };
            for g in ghosts {
                if dist(g.pos, camera.position) > MAX_DIST {
                    continue;
                }
                let age = now.saturating_sub(g.start_ms) as f32;
                let t = (age / 620.0).clamp(0.0, 1.0);
                let h = ghost_hop(t, config.drop_style, config.amp());
                let wob = if config.drop_style == DropStyle::Tumble {
                    0.18 * (t * std::f32::consts::TAU).sin()
                } else {
                    0.0
                };
                let dust = ParticleOptions::dust(keys.dust_particle, [1.0, 0.95, 0.8], 0.7);
                host.add_particle(
                    &dust,
                    [g.pos[0] + f64::from(wob), g.pos[1] + 0.15 + f64::from(h), g.pos[2]],
                    [0.0, 0.01, 0.0],
                );
                if t > 0.92 {
                    emit_landing_dust(host, &keys, [g.pos[0], g.pos[1] + 0.05, g.pos[2]], g.seed, config.particle_style);
                }
            }
            // Marca pousados para não repetir a poeira todo tick.
            let mut inner = self.lock();
            for g in &mut inner.ghosts {
                if now.saturating_sub(g.start_ms) > 570 {
                    g.landed = true;
                }
            }
            inner.ghosts.retain(|g| !g.landed || now.saturating_sub(g.start_ms) < 620);
        }
    }

    fn submit_custom_geometry(
        &self,
        host: &dyn ClientHost,
        event: &mut SubmitCustomGeometryEvent<'_>,
    ) {
        self.submit_geometry(host, event);
    }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

// ---------------------------------------------------------------------------
// Desenho das cópias (colocar, minerando, quebrar + lascas cúbicas).
// ---------------------------------------------------------------------------

impl Mod {
    fn submit_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        let keys = match self.lock().keys.clone() {
            Some(keys) => keys,
            None => return,
        };
        let config = read_config(&keys, host);
        if config.off() || !host.playing() {
            return;
        }
        let now = host.millis();
        let cam = event.view.camera_position();
        let level = host.level(&event.view.camera.dimension);
        let amp = config.amp();
        let calm = config.calm();

        let anims: Vec<Anim> = {
            let mut inner = self.lock();
            inner.anims.retain_mut(|anim| {
                if anim.start_ms.is_none() {
                    anim.start_ms = Some(now);
                }
                let age = now.saturating_sub(anim.start_ms.unwrap()) as f32;
                let (dur, grace) = match anim.kind {
                    Kind::Place => (config.place_ms(), GRACE_MS as f32),
                    Kind::Break => (config.break_ms(), 0.0),
                };
                age < dur + grace
            });
            inner.anims.clone()
        };
        let mining: Vec<Mining> = {
            let mut list = self.lock().mining.clone();
            if !config.mine {
                list.clear();
            } else {
                list.retain_mut(|m| {
                    let still_there = match level.and_then(|level| level.block_state(host, m.pos)) {
                        Some(state) => {
                            state.block() == m.state.block()
                                && !keys.replaceable.contains(&state.block())
                        }
                        None => level.is_none(),
                    };
                    if !still_there {
                        return false;
                    }
                    if let Some(settled) = m.settled_ms {
                        return now.saturating_sub(settled) < GRACE_MS;
                    }
                    let silence = now.saturating_sub(m.last_update_ms) as f32;
                    if mining_env(m.stopped, silence) == Some(0.0) {
                        m.settled_ms = Some(now);
                    }
                    true
                });
            }
            self.lock().mining = list.clone();
            list
        };
        let bursts: Vec<Burst> = {
            let mut inner = self.lock();
            inner
                .bursts
                .retain(|b| (now.saturating_sub(b.start_ms) as f32) < b.dur_ms);
            inner.bursts.clone()
        };
        if anims.is_empty() && mining.is_empty() && bursts.is_empty() {
            return;
        }
        draw_bursts(event, &bursts, cam, now, calm);

        struct Job {
            pos: [i32; 3],
            state: BlockState,
            transform: [f32; 12],
            alpha: f32,
        }
        let mut jobs: Vec<Job> = Vec::new();
        let push_piece = |jobs: &mut Vec<Job>,
                              pos: [i32; 3],
                              state: BlockState,
                              pose: Pose,
                              partner: Option<([i32; 3], BlockState, [i32; 3])>| {
            let matrix = pose.matrix();
            jobs.push(Job {
                pos,
                state,
                transform: instance_transform(matrix, pose.off),
                alpha: pose.alpha,
            });
            if let Some((ppos, pstate, delta)) = partner {
                jobs.push(Job {
                    pos: ppos,
                    state: pstate,
                    transform: instance_transform_pivot(matrix, pose.off, delta),
                    alpha: pose.alpha,
                });
            }
        };

        for anim in &anims {
            let enabled = match anim.kind {
                Kind::Place => config.place,
                Kind::Break => config.break_,
            };
            if !enabled {
                continue;
            }
            let state_text = host.block_state_string(anim.state).unwrap_or_default();
            // Bloco-entidade: parado ao colocar; ao quebrar já sumiu e a
            // cópia que encolhe/gira pode aparecer.
            if anim.kind == Kind::Place && be_rendered(&state_text) {
                continue;
            }
            let partner = partner_delta(&state_text).and_then(|delta| {
                if is_secondary_part(&state_text)
                    && anims.iter().any(|a| {
                        a.kind == anim.kind
                            && a.pos
                                == [
                                    anim.pos[0] + delta[0],
                                    anim.pos[1] + delta[1],
                                    anim.pos[2] + delta[2],
                                ]
                    })
                {
                    return None; // a principal desenha as duas
                }
                let ppos = [anim.pos[0] + delta[0], anim.pos[1] + delta[1], anim.pos[2] + delta[2]];
                let pstate = anims
                    .iter()
                    .find(|a| a.kind == anim.kind && a.pos == ppos)
                    .map(|a| a.state)
                    .or_else(|| {
                        level
                            .and_then(|level| level.block_state(host, ppos))
                            .filter(|st| st.block() == anim.state.block())
                    })?;
                let pivot = if is_secondary_part(&state_text) {
                    [-delta[0], -delta[1], -delta[2]]
                } else {
                    delta
                };
                Some((ppos, pstate, pivot))
            });
            if partner.is_none()
                && is_secondary_part(&state_text)
                && partner_delta(&state_text).is_some()
                && anim.kind == Kind::Place
            {
                // Secundária cuja principal também anima: ela não desenha
                // sozinha (a principal já desenhou a peça). Se a principal
                // não veio, partner acima já resolveu pelo mundo.
                let delta = partner_delta(&state_text).unwrap();
                let main_pos = [anim.pos[0] + delta[0], anim.pos[1] + delta[1], anim.pos[2] + delta[2]];
                if anims.iter().any(|a| a.kind == anim.kind && a.pos == main_pos) {
                    continue;
                }
            }
            let age = now.saturating_sub(anim.start_ms.unwrap()) as f32;
            let pose = match anim.kind {
                Kind::Place => {
                    let dur = config.place_ms();
                    if age >= dur {
                        // Graça: assentada um fio menor enquanto o bloco
                        // real volta na remontagem.
                        Pose {
                            sx: 0.999,
                            sy: 0.999,
                            sz: 0.999,
                            ..Pose::IDENTITY
                        }
                    } else {
                        place_pose(age / dur, config.place_style, amp, calm)
                    }
                }
                Kind::Break => break_pose(
                    age / config.break_ms(),
                    config.break_style,
                    amp * config.break_strength,
                ),
            };
            push_piece(&mut jobs, anim.pos, anim.state, pose, partner);
            if anim.kind == Kind::Break && config.cubic {
                // Lascas cúbicas 3D do próprio bloco (modelo
                // texturizado) saltando e tombando — em TODOS os
                // estilos: no Cartoon/Anime elas acompanham a
                // animação desenhada, sem partícula solta do jogo.
                let t = (age / config.break_ms()).clamp(0.0, 1.0);
                for index in 0..FRAGMENTS {
                    let frag = fragment(anim.seed, index, t, config.drop_style);
                    let matrix = mat_mul(
                        rot_y(frag.yaw),
                        mat_mul(rot_x(frag.tilt), [
                            [frag.scale, 0.0, 0.0],
                            [0.0, frag.scale, 0.0],
                            [0.0, 0.0, frag.scale],
                        ]),
                    );
                    let mc = mat_vec(matrix, [0.5, 0.5, 0.5]);
                    jobs.push(Job {
                        pos: anim.pos,
                        state: anim.state,
                        transform: [
                            matrix[0][0],
                            matrix[0][1],
                            matrix[0][2],
                            0.5 + frag.center[0] - mc[0],
                            matrix[1][0],
                            matrix[1][1],
                            matrix[1][2],
                            0.5 + frag.center[1] - mc[1],
                            matrix[2][0],
                            matrix[2][1],
                            matrix[2][2],
                            0.5 + frag.center[2] - mc[2],
                        ],
                        alpha: frag.alpha,
                    });
                }
            }
        }

        if config.mine {
            for m in &mining {
                let state_text = host.block_state_string(m.state).unwrap_or_default();
                if be_rendered(&state_text) {
                    continue;
                }
                let partner = partner_delta(&state_text).and_then(|delta| {
                    let ppos = [m.pos[0] + delta[0], m.pos[1] + delta[1], m.pos[2] + delta[2]];
                    level
                        .and_then(|level| level.block_state(host, ppos))
                        .filter(|st| st.block() == m.state.block())
                        .map(|pstate| (ppos, pstate, delta))
                });
                let pose = if m.settled_ms.is_some() {
                    Pose {
                        sx: 0.999,
                        sy: 0.999,
                        sz: 0.999,
                        ..Pose::IDENTITY
                    }
                } else {
                    let silence = now.saturating_sub(m.last_update_ms) as f32;
                    let env = mining_env(m.stopped, silence).unwrap_or(1.0);
                    mine_pose(
                        now.saturating_sub(m.started_ms) as f32,
                        now.saturating_sub(m.hit_ms) as f32,
                        m.progress,
                        config.mine_style,
                        amp * config.mine_strength,
                        config.mine_speed,
                        env,
                    )
                };
                push_piece(&mut jobs, m.pos, m.state, pose, partner);
            }
        }

        let mut by_model: HashMap<ModelRef, Vec<ModelInstance>> = HashMap::new();
        // Lascas da mesma célula reusam a luz da cópia principal.
        let mut light_cache: HashMap<[i32; 3], LightCoords> = HashMap::new();
        for job in &jobs {
            let center = [
                f64::from(job.pos[0]) + 0.5,
                f64::from(job.pos[1]) + 0.5,
                f64::from(job.pos[2]) + 0.5,
            ];
            if dist(center, cam) > MAX_DIST {
                continue;
            }
            let (model, tint_index) = {
                let mut inner = self.lock();
                *inner.models.entry(job.state).or_insert_with(|| {
                    let model = host.render_assets().block_state_model(job.state).ok();
                    let tint_index = host
                        .block_sprites(&[job.state])
                        .into_iter()
                        .next()
                        .flatten()
                        .and_then(|sprites| {
                            [1_usize, 0, 2, 3, 4, 5].into_iter().find_map(|side| {
                                sprites.sides[side]
                                    .iter()
                                    .map(|face| face.tint_index)
                                    .find(|&index| index >= 0)
                            })
                        })
                        .unwrap_or(-1);
                    (model, tint_index)
                })
            };
            let Some(model) = model else { continue };
            let tint = if tint_index >= 0 {
                0xFF00_0000
                    | (host
                        .block_tint_color(job.state, tint_index, job.pos)
                        .unwrap_or(0x00FF_FFFF)
                        & 0x00FF_FFFF)
            } else {
                0xFFFF_FFFF
            };
            // Luz constante do bloco assentado (máximo dos vizinhos),
            // nunca a de dentro da célula opaca — ver `brightest_light`.
            let light = *light_cache.entry(job.pos).or_insert_with(|| {
                level
                    .map(|level| {
                        let mut samples = [(0_i32, 0_i32); 7];
                        for (sample, off) in samples.iter_mut().zip(LIGHT_OFFSETS) {
                            let at = [
                                job.pos[0] + off[0],
                                job.pos[1] + off[1],
                                job.pos[2] + off[2],
                            ];
                            *sample = (
                                level.brightness(host, LightLayer::Block, at).unwrap_or(0),
                                level.brightness(host, LightLayer::Sky, at).unwrap_or(15),
                            );
                        }
                        brightest_light(&samples)
                    })
                    .unwrap_or(LightCoords::FULL_BRIGHT)
            });
            let alpha = (job.alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
            by_model.entry(model).or_default().push(
                ModelInstance::new(
                    [f64::from(job.pos[0]), f64::from(job.pos[1]), f64::from(job.pos[2])],
                    job.transform,
                    tint,
                    light,
                    Overlay::NONE,
                )
                .with_color((alpha << 24) | 0x00FF_FFFF),
            );
        }
        for (model, instances) in by_model {
            let _ = event.draw.draw_model_instances(model, &instances);
        }
    }
}


// ---------------------------------------------------------------------------
// Explosões em quadros (Cartoon fogo / Anime shock azul), formas
// billboard originais desenhadas por código — sem sprite customizado
// na API, o desenho próprio é a rota que parece as referências.
// ---------------------------------------------------------------------------

fn argb(alpha: f32, rgb: u32) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    (a << 24) | (rgb & 0x00FF_FFFF)
}

/// Escala e opacidade do quadro em t (0..1): cresce rápido, segura,
/// dissipa até zero no fim — nunca some de repente.
/// Tamanho base do desenho na base (v0.1.6: 0,72 — discreto demais
/// no vídeo do Artur; v0.1.7: 0,86, meio-termo sem cobrir o giro).
const BURST_SIZE: f32 = 0.86;
/// Achatamento vertical do desenho na base (v0.1.6: 0,55).
const BURST_FLAT: f32 = 0.60;

fn burst_envelope(t: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let scale = 0.35 + 0.65 * ease_out_cubic((t / 0.55).clamp(0.0, 1.0));
    let alpha = if t < 0.55 {
        1.0
    } else {
        1.0 - smoothstep((t - 0.55) / 0.45)
    };
    (scale, alpha.clamp(0.0, 1.0))
}

struct Billboard {
    center: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
}

impl Billboard {
    fn at(&self, x: f32, y: f32) -> [f64; 3] {
        [
            self.center[0] + self.right[0] * f64::from(x) + self.up[0] * f64::from(y),
            self.center[1] + self.right[1] * f64::from(x) + self.up[1] * f64::from(y),
            self.center[2] + self.right[2] * f64::from(x) + self.up[2] * f64::from(y),
        ]
    }
    /// Polígono convexo 2D como leque de triângulos (quad degenerado).
    fn poly(&self, quads: &mut Vec<WorldQuad>, pts: &[(f32, f32)], color: u32) {
        if pts.len() < 3 {
            return;
        }
        let c = self.at(0.0, 0.0);
        for i in 0..pts.len() {
            let a = self.at(pts[i].0, pts[i].1);
            let b = self.at(pts[(i + 1) % pts.len()].0, pts[(i + 1) % pts.len()].1);
            quads.push(WorldQuad::new([c, a, b, b], color, WorldDepth::Tested));
        }
    }
    /// Mancha arredondada irregular (nuvem/bola de fogo), determinística.
    fn blob(
        &self,
        quads: &mut Vec<WorldQuad>,
        cx: f32,
        cy: f32,
        r: f32,
        seed: u64,
        wobble: f32,
        color: u32,
    ) {
        let n = 14;
        let mut pts = Vec::with_capacity(n);
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            let phase = rand01(seed, 3) * std::f32::consts::TAU;
            let rr = r
                * (1.0
                    + wobble * 0.55 * (a * 3.0 + phase).sin()
                    + wobble * 0.30 * (a * 5.0 + phase * 1.7).sin());
            pts.push((cx + rr * a.cos(), cy + rr * a.sin() * 0.92));
        }
        // Leque a partir do centro da mancha, não do centro do billboard.
        let c = self.at(cx, cy);
        for i in 0..n {
            let a = self.at(pts[i].0, pts[i].1);
            let b = self.at(pts[(i + 1) % n].0, pts[(i + 1) % n].1);
            quads.push(WorldQuad::new([c, a, b, b], color, WorldDepth::Tested));
        }
    }
    /// Estrela de impacto com pontas, centrada em (cx, cy).
    fn star(&self, quads: &mut Vec<WorldQuad>, cx: f32, cy: f32, r: f32, spikes: usize, rot: f32, color: u32) {
        let mut pts = Vec::with_capacity(spikes * 2);
        for i in 0..spikes * 2 {
            let a = rot + i as f32 / (spikes * 2) as f32 * std::f32::consts::TAU;
            let rr = if i % 2 == 0 { r } else { r * 0.42 };
            pts.push((cx + rr * a.cos(), cy + rr * a.sin() * 0.6));
        }
        // Leque a partir do centro da estrela.
        let c = self.at(cx, cy);
        for i in 0..pts.len() {
            let a = self.at(pts[i].0, pts[i].1);
            let b = self.at(pts[(i + 1) % pts.len()].0, pts[(i + 1) % pts.len()].1);
            quads.push(WorldQuad::new([c, a, b, b], color, WorldDepth::Tested));
        }
    }
    /// Chama em gota subindo.
    fn flame(&self, quads: &mut Vec<WorldQuad>, cx: f32, base: f32, w: f32, h: f32, lean: f32, color: u32) {
        let pts = [
            (cx - w, base),
            (cx - w * 0.55, base + h * 0.45),
            (cx + lean, base + h),
            (cx + w * 0.55, base + h * 0.45),
            (cx + w, base),
            (cx, base - h * 0.12),
        ];
        self.poly(quads, &pts, color);
    }
}

fn draw_bursts(
    event: &mut SubmitCustomGeometryEvent<'_>,
    bursts: &[Burst],
    cam: [f64; 3],
    now: u64,
    calm: bool,
) {
    let mut quads: Vec<WorldQuad> = Vec::new();
    let mut lines: Vec<WorldLine> = Vec::new();
    for burst in bursts {
        if dist(burst.center, cam) > MAX_DIST {
            continue;
        }
        let t = (now.saturating_sub(burst.start_ms) as f32 / burst.dur_ms).clamp(0.0, 1.0);
        let (grow, alpha) = burst_envelope(t);
        if alpha <= 0.01 {
            continue;
        }
        // Base billboard: de frente para a câmera, um fio à frente do
        // bloco para a explosão não nascer dentro dele.
        let mut dir = [
            cam[0] - burst.center[0],
            cam[1] - burst.center[1],
            cam[2] - burst.center[2],
        ];
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt().max(0.001);
        dir = [dir[0] / len, dir[1] / len, dir[2] / len];
        let mut right = [-dir[2], 0.0, dir[0]];
        let rl = (right[0] * right[0] + right[2] * right[2]).sqrt();
        if rl < 0.05 {
            right = [1.0, 0.0, 0.0];
        } else {
            right = [right[0] / rl, 0.0, right[2] / rl];
        }
        let up = [
            dir[1] * right[2] - dir[2] * right[1],
            dir[2] * right[0] - dir[0] * right[2],
            dir[0] * right[1] - dir[1] * right[0],
        ];
        // v0.1.7: efeito achatado e ancorado na BASE do bloco —
        // fumaça saindo de baixo quando ele cai/assenta, sem cobrir
        // o giro, mas ~40% maior que a v0.1.6 (discreta demais no
        // vídeo dele): largura ~1,9 bloco no pico ao colocar,
        // altura ~0,5. Opacidades reforçadas para ler sobre grama.
        let size = BURST_SIZE * burst.scale * grow * if calm { 0.8 } else { 1.0 };
        let flat = size * BURST_FLAT;
        let bb = Billboard {
            center: [
                burst.center[0] + dir[0] * 0.16,
                burst.center[1] - 0.48,
                burst.center[2] + dir[2] * 0.16,
            ],
            right: [right[0] * f64::from(size), right[1] * f64::from(size), right[2] * f64::from(size)],
            up: [up[0] * f64::from(flat), up[1] * f64::from(flat), up[2] * f64::from(flat)],
        };
        match burst.style {
            ParticleStyle::Cartoon => draw_cartoon_fire(&bb, &mut quads, t, alpha, burst.seed),
            ParticleStyle::Anime => {
                draw_anime_shock(&bb, &mut quads, &mut lines, t, alpha, burst.seed)
            }
            ParticleStyle::Pixel => {}
        }
    }
    if !quads.is_empty() {
        let _ = event.draw.quads(&quads);
    }
    if !lines.is_empty() {
        let _ = event.draw.lines(&lines);
    }
}

/// Cartoon (v0.1.6): fogo contido na BASE do bloco — impacto baixo,
/// bola de fogo achatada e nuvem de fumaça expandindo para os lados
/// rente ao chão, como poeira saindo de baixo quando o bloco assenta.
/// Coordenadas locais: x -1,2..1,2, y 0..~0,9 (achatado no billboard).
fn draw_cartoon_fire(bb: &Billboard, quads: &mut Vec<WorldQuad>, t: f32, alpha: f32, seed: u64) {
    // Impacto baixo e curto, rente à base.
    if t < 0.25 {
        let a = alpha * (1.0 - t / 0.25) * 0.85;
        bb.star(quads, 0.0, 0.16, 0.55, 9, rand01(seed, 1) * 0.6, argb(a, 0xFF7A1A));
        bb.star(quads, 0.0, 0.18, 0.36, 9, 0.35 + rand01(seed, 1) * 0.6, argb(a, 0xFFC21F));
    }
    // Bola de fogo achatada abraçando a base.
    if (0.08..0.58).contains(&t) {
        let local = ((t - 0.08) / 0.50).clamp(0.0, 1.0);
        let a = alpha * (1.0 - smoothstep((local - 0.65) / 0.35)) * 0.97;
        let widen = 0.55 + local * 0.55;
        for (cx, r, rgb) in [
            (-widen, 0.30, 0xF2541B),
            (widen, 0.30, 0xF2541B),
            (-widen * 0.55, 0.36, 0xFF7A1A),
            (widen * 0.55, 0.36, 0xFF7A1A),
            (0.0, 0.40, 0xFFA51F),
        ] {
            bb.blob(quads, cx, 0.16, r, seed ^ (cx * 100.0) as i64 as u64, 0.22, argb(a, rgb));
        }
        bb.blob(quads, 0.0, 0.22, 0.24, seed ^ 0xC3, 0.18, argb(a, 0xFFD23F));
        bb.blob(quads, 0.0, 0.26, 0.13, seed ^ 0xD4, 0.15, argb(a, 0xFFF3C4));
        // Lambidas de chama curtas nas laterais da base.
        for side in [-1.0_f32, 1.0] {
            let x = side * (0.42 + local * 0.35);
            bb.flame(quads, x, 0.02, 0.13, 0.42, side * 0.18, argb(a * 0.9, 0xFF7A1A));
            bb.flame(quads, x, 0.04, 0.07, 0.28, side * 0.12, argb(a, 0xFFD23F));
        }
    }
    // Fumaça saindo de baixo: baforadas que expandem para os lados
    // rente ao chão e dissipam, sem subir na frente do bloco.
    if t > 0.30 {
        let local = ((t - 0.30) / 0.70).clamp(0.0, 1.0);
        for i in 0..8 {
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let row = (i / 2) as f32;
            let out = 0.28 + local * (0.55 + row * 0.16) + rand01(seed, i as u32) * 0.12;
            let cx = side * out;
            let cy = 0.08 + row * 0.10 + local * 0.14;
            let r = 0.17 + local * 0.14 + rand01(seed ^ 0xF6, i as u32) * 0.06;
            let rgb = if local < 0.35 {
                if i % 4 < 2 { 0xFF8A3D } else { 0xFFF1E0 }
            } else if local < 0.7 {
                if i % 2 == 0 { 0xF5E9DC } else { 0xD8D2CC }
            } else {
                0xC9C4BE
            };
            bb.blob(quads, cx, cy, r, seed ^ (i as u64 * 7919), 0.30, argb(alpha * 0.96, rgb));
        }
    }
}

/// Anime (v0.1.6): shock elétrico azul contido na BASE — núcleo baixo
/// e pequeno, raios quase horizontais rente ao chão, fumaça cinza
/// expandindo para os lados e chamas azuis curtas na base.
fn draw_anime_shock(
    bb: &Billboard,
    quads: &mut Vec<WorldQuad>,
    lines: &mut Vec<WorldLine>,
    t: f32,
    alpha: f32,
    seed: u64,
) {
    // Fumaça cinza expandindo para os lados, rente ao chão.
    for i in 0..8 {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let row = (i / 2) as f32;
        let out = 0.30 + t * (0.55 + row * 0.15) + rand01(seed, i as u32) * 0.10;
        let cx = side * out;
        let cy = 0.08 + row * 0.11 + t * 0.12;
        let r = 0.18 + t * 0.12 + rand01(seed ^ 0x51, i as u32) * 0.06;
        let rgb = if i % 2 == 0 { 0x5A5F6B } else { 0x767C89 };
        bb.blob(quads, cx, cy, r, seed ^ (i as u64 * 104729), 0.28, argb(alpha * 0.92, rgb));
    }
    // Chamas azuis curtas subindo da base, nas laterais.
    if t < 0.85 {
        let a = alpha * (1.0 - smoothstep((t - 0.6) / 0.25));
        for i in 0..5 {
            let x = -0.62 + i as f32 * 0.31 + (rand01(seed ^ 0x62, i as u32) - 0.5) * 0.10;
            let h = (0.34 + rand01(seed ^ 0x73, i as u32) * 0.30) * (0.6 + t * 0.8);
            let lean = x.signum() * 0.16;
            bb.flame(quads, x, 0.0, 0.12, h, lean, argb(a * 0.9, 0x1E9BFF));
            bb.flame(quads, x, 0.02, 0.07, h * 0.68, lean * 0.7, argb(a, 0x7FE3FF));
        }
    }
    // Raios pontudos quase horizontais, expandindo rente ao chão.
    let reach = 0.30 + ease_out_cubic((t / 0.6).clamp(0.0, 1.0)) * 0.85;
    for i in 0..8 {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let lift = -0.08 + (i / 2) as f32 * 0.16 + rand01(seed ^ 0x95, i as u32) * 0.08;
        let kink = (rand01(seed ^ 0xA6, i as u32) - 0.5) * 0.22;
        let p0 = bb.at(side * 0.10, 0.14);
        let p1 = bb.at(side * reach * 0.55, 0.14 + lift * 0.5 + kink);
        let p2 = bb.at(side * reach, 0.10 + lift);
        let color = argb(alpha, if i % 3 == 0 { 0xBFF2FF } else { 0x2EC5FF });
        lines.push(WorldLine::new(p0, p1, color, 2.4, WorldDepth::Tested));
        lines.push(WorldLine::new(p1, p2, color, 1.7, WorldDepth::Tested));
    }
    // Núcleo brilhante baixo e pequeno, pulsante.
    let pulse = 1.0 + 0.18 * (t * 22.0).sin();
    bb.blob(quads, 0.0, 0.14, 0.22 * pulse, seed ^ 0xB7, 0.16, argb(alpha, 0x2EC5FF));
    bb.blob(quads, 0.0, 0.16, 0.13 * pulse, seed ^ 0xC8, 0.14, argb(alpha, 0x9BEBFF));
    bb.blob(quads, 0.0, 0.17, 0.07 * pulse, seed ^ 0xD9, 0.12, argb(alpha, 0xFFFFFF));
}

struct Fragment {
    center: [f32; 3],
    scale: f32,
    yaw: f32,
    tilt: f32,
    alpha: f32,
}

fn fragment(seed: u64, index: usize, t: f32, style: DropStyle) -> Fragment {
    let h = hash64(seed ^ (index as u64).wrapping_mul(0xD1B5_4A32_D192_ED03));
    let t = t.clamp(0.0, 1.0);
    let start = [
        (rand01(h, 0) - 0.5) * 0.5,
        (rand01(h, 16) - 0.5) * 0.5,
        (rand01(h, 32) - 0.5) * 0.5,
    ];
    let spread = match style {
        DropStyle::Hop => 0.55,
        DropStyle::Slime => 0.35,
        DropStyle::Tumble => 0.7,
    };
    let hop = ghost_hop(t, style, 1.0) * (0.7 + 0.6 * rand01(h, 8));
    Fragment {
        center: [
            start[0] + (rand01(h, 48) - 0.5) * 2.0 * spread * t,
            start[1] + hop - 0.35 * t * t,
            start[2] + (rand01(h, 24) - 0.5) * 2.0 * spread * t,
        ],
        scale: (0.16 + 0.13 * rand01(h, 12)) * (1.0 - 0.3 * t),
        yaw: (3.0 + 5.0 * rand01(h, 28)) * t,
        tilt: (2.0 + 4.0 * rand01(h, 40)) * t,
        alpha: if t < 0.6 { 1.0 } else { 1.0 - (t - 0.6) / 0.4 },
    }
}

// ---------------------------------------------------------------------------
// Partículas: sprite namespaced + fallback visível de poeira.
// ---------------------------------------------------------------------------

fn chip_sprite_name(texture: &str) -> String {
    if texture.contains(':') {
        texture.to_string()
    } else {
        format!("minecraft:{texture}")
    }
}

fn emit_chips(
    host: &mut dyn ClientHost,
    keys: &Keys,
    state: BlockState,
    pos: [i32; 3],
    seed: u64,
    count: usize,
    style: ParticleStyle,
) {
    // Cartoon/Anime nunca emitem partícula solta (v0.1.6).
    if style != ParticleStyle::Pixel {
        return;
    }
    let sprite = host
        .block_sprites(&[state])
        .into_iter()
        .next()
        .flatten()
        .and_then(|sprites| {
            [3_usize, 2, 5, 4, 1, 0]
                .into_iter()
                .find_map(|side| sprites.sides[side].first())
                .map(|face| (face.texture.clone(), face.tint_index))
        });
    let center = [
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]) + 0.5,
        f64::from(pos[2]) + 0.5,
    ];
    match sprite {
        Some((texture, tint_index)) => {
            let tint = if tint_index >= 0 {
                host.block_tint_color(state, tint_index, pos).unwrap_or(0xFF_FFFF)
            } else {
                0xFF_FFFF
            };
            let options =
                ParticleOptions::block(keys.block_particle, chip_sprite_name(&texture), tint & 0x00FF_FFFF);
            for i in 0..count {
                let (at, velocity) = chip_spawn(seed, i, center);
                host.add_particle(&options, at, velocity);
            }
        }
        None => {
            // Fallback visível: poeira clara no lugar das lascas.
            let dust = ParticleOptions::dust(keys.dust_particle, [0.9, 0.85, 0.75], 1.1);
            for i in 0..count.min(16) {
                let (at, velocity) = chip_spawn(seed, i, center);
                host.add_particle(&dust, at, velocity);
            }
        }
    }
}

/// Nasce numa casca fora do cubo, voando para fora e para cima (chips
/// maiores quicando sobre as partículas vanilla).
fn chip_spawn(seed: u64, index: usize, center: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let h = hash64(seed ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let dir = [
        f64::from(rand01(h, 0) - 0.5) * 2.0,
        f64::from(rand01(h, 16) - 0.5) * 2.0,
        f64::from(rand01(h, 32) - 0.5) * 2.0,
    ];
    let len = (dir[0].powi(2) + dir[1].powi(2) + dir[2].powi(2)).sqrt().max(0.2);
    let unit = [dir[0] / len, dir[1] / len, dir[2] / len];
    let radius = 0.58 + 0.12 * f64::from(rand01(h, 40));
    let at = [
        center[0] + unit[0] * radius,
        center[1] + unit[1] * radius,
        center[2] + unit[2] * radius,
    ];
    let speed = 0.16 + 0.14 * f64::from(rand01(h, 48));
    let velocity = [
        unit[0] * speed,
        unit[1] * speed * 0.6 + 0.14 + 0.10 * f64::from(rand01(h, 8)),
        unit[2] * speed,
    ];
    (at, velocity)
}

fn emit_sparks(host: &mut dyn ClientHost, keys: &Keys, center: [f64; 3], seed: u64, count: usize, style: ParticleStyle) {
    if style != ParticleStyle::Pixel {
        return;
    }
    // Faíscas brancas (end_rod) + um fio de poeira branca de fallback.
    let spark = ParticleOptions::simple(keys.spark_particle);
    let dust = ParticleOptions::dust(keys.dust_particle, [1.0, 1.0, 1.0], 0.6);
    for i in 0..count {
        let (at, velocity) = chip_spawn(seed ^ 0x5A17_C0DE, i, center);
        host.add_particle(&spark, at, [velocity[0] * 0.7, velocity[1] * 0.7, velocity[2] * 0.7]);
        if i % 3 == 0 {
            host.add_particle(&dust, at, velocity);
        }
    }
}

fn emit_ring(host: &mut dyn ClientHost, keys: &Keys, center: [f64; 3], radius: f64, count: usize, style: ParticleStyle) {
    if style != ParticleStyle::Pixel {
        return;
    }
    let dust = ParticleOptions::dust(keys.dust_particle, [1.0, 0.92, 0.75], 1.0);
    for i in 0..count {
        let a = std::f64::consts::TAU * i as f64 / count as f64;
        let at = [
            center[0] + radius * a.cos(),
            center[1] - 0.42,
            center[2] + radius * a.sin(),
        ];
        host.add_particle(&dust, at, [0.10 * a.cos(), 0.02, 0.10 * a.sin()]);
    }
}

fn emit_landing_dust(host: &mut dyn ClientHost, keys: &Keys, pos: [f64; 3], seed: u64, style: ParticleStyle) {
    if style != ParticleStyle::Pixel {
        return;
    }
    let dust = ParticleOptions::dust(keys.dust_particle, [0.85, 0.8, 0.7], 0.9);
    for i in 0..8 {
        let h = hash64(seed ^ (i as u64).wrapping_mul(0x1234_5678_9ABC_DEF0));
        let a = f64::from(rand01(h, 0)) * std::f64::consts::TAU;
        host.add_particle(
            &dust,
            [pos[0] + 0.25 * a.cos(), pos[1], pos[2] + 0.25 * a.sin()],
            [0.06 * a.cos(), 0.015, 0.06 * a.sin()],
        );
    }
}

fn emit_place_fx(
    host: &mut dyn ClientHost,
    keys: &Keys,
    config: &Config,
    anim: &Anim,
    now: u64,
    delayed: &mut Vec<Delayed>,
) {
    let center = [
        f64::from(anim.pos[0]) + 0.5,
        f64::from(anim.pos[1]) + 0.5,
        f64::from(anim.pos[2]) + 0.5,
    ];
    let strength = config.place_fx_strength * config.amp();
    if config.particle_style != ParticleStyle::Pixel {
        return; // Cartoon/Anime: animação em quadros no render.
    }
    match config.place_fx {
        PlaceFx::Off => {}
        PlaceFx::Bits => {
            if config.chips {
                let n = (12.0 * strength).round() as usize;
                emit_chips(host, keys, anim.state, anim.pos, anim.seed, n.clamp(4, 28), config.particle_style);
            }
        }
        PlaceFx::Poof => {
            let dust = ParticleOptions::dust(keys.dust_particle, [1.0, 1.0, 1.0], 1.2);
            let n = (16.0 * strength).round() as usize;
            for i in 0..n.clamp(6, 36) {
                let (at, velocity) = chip_spawn(anim.seed, i, center);
                host.add_particle(&dust, at, [velocity[0] * 0.5, velocity[1] * 0.4, velocity[2] * 0.5]);
            }
        }
        PlaceFx::Shockwave => {
            emit_ring(host, keys, center, 0.55, 14, config.particle_style);
            if delayed.len() < 32 {
                delayed.push(Delayed {
                    at_ms: now + 110,
                    pos: center,
                    kind: 0,
                    seed: anim.seed,
                });
            }
        }
        PlaceFx::Explosion => {
            if config.chips {
                let n = (30.0 * strength).round() as usize;
                emit_chips(host, keys, anim.state, anim.pos, anim.seed, n.clamp(10, 48), config.particle_style);
            }
            if config.sparks {
                emit_sparks(host, keys, center, anim.seed, 12, config.particle_style);
            }
            emit_ring(host, keys, center, 0.7, 16, config.particle_style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn place_styles_settle_exactly_at_scale_one() {
        for style in [PlaceStyle::Pop, PlaceStyle::Twirl, PlaceStyle::Drop] {
            for amp in [0.3, 1.0, 2.0] {
                for calm in [false, true] {
                    let end = place_pose(1.0, style, amp, calm);
                    assert!(approx(end.sx, 1.0) && approx(end.sy, 1.0) && approx(end.sz, 1.0));
                    assert!(approx(end.yaw, 0.0));
                    assert!(end.off.iter().all(|v| approx(*v, 0.0)));
                    assert!(approx(end.alpha, 1.0));
                    // Perto do fim já está quase assentado (sem salto).
                    let near = place_pose(0.99, style, amp, calm);
                    assert!((near.sx - 1.0).abs() < 0.05, "{style:?} sx {}", near.sx);
                }
            }
        }
    }

    #[test]
    fn burst_frames_grow_and_dissipate_to_zero() {
        let (s0, a0) = burst_envelope(0.0);
        let (s1, a1) = burst_envelope(0.5);
        let (_s2, a2) = burst_envelope(1.0);
        assert!(s1 > s0, "quadro cresce: {s0} -> {s1}");
        assert!(approx(a0, 1.0) && approx(a1, 1.0));
        assert!(approx(a2, 0.0), "dissipa até zero, sem sumir de repente");
        // Opacidade nunca sobe depois de começar a dissipar.
        let mut prev = 1.0;
        for i in 55..=100 {
            let (_, a) = burst_envelope(i as f32 / 100.0);
            assert!(a <= prev + 1e-4);
            prev = a;
        }
    }

    #[test]
    fn twirl_makes_a_full_turn_with_overshoot() {
        let start = place_pose(0.0, PlaceStyle::Twirl, 1.0, false);
        assert!(approx(start.yaw, -std::f32::consts::TAU));
        // Passa do ponto (overshoot positivo) antes de assentar.
        let mut overshot = false;
        let mut turned = false;
        for i in 0..=100 {
            let p = place_pose(i as f32 / 100.0, PlaceStyle::Twirl, 1.0, false);
            overshot |= p.yaw > 0.02;
            turned |= p.yaw < -3.0;
            assert!(p.sx > 0.3 && p.sx < 1.35);
        }
        assert!(overshot && turned);
    }

    #[test]
    fn pop_overshoots_and_drop_falls_then_squashes() {
        let mut pop_over = false;
        for i in 0..=100 {
            pop_over |= place_pose(i as f32 / 100.0, PlaceStyle::Pop, 1.0, false).sx > 1.03;
        }
        assert!(pop_over);
        let falling = place_pose(0.1, PlaceStyle::Drop, 1.0, false);
        assert!(falling.off[1] > 0.3, "drop nasce acima: {}", falling.off[1]);
        let landed = place_pose(0.72, PlaceStyle::Drop, 1.0, false);
        // No amasso o centro afunda só um fio (ligação suave da queda).
        assert!(landed.off[1] < 0.0 && landed.off[1] > -0.04);
        let mut squashed = false;
        for i in 60..=100 {
            squashed |= place_pose(i as f32 / 100.0, PlaceStyle::Drop, 1.0, false).sy < 0.97;
        }
        assert!(squashed);
    }

    #[test]
    fn calm_has_no_hop_no_hit_stop_and_smaller_amp() {
        for style in [PlaceStyle::Pop, PlaceStyle::Twirl] {
            for i in 0..=20 {
                let p = place_pose(i as f32 / 20.0, style, 0.5, true);
                assert!(approx(p.off[1], 0.0));
            }
        }
        assert!(approx(hit_stop(0.1, true), 0.1));
        assert!(hit_stop(0.1, false) < 0.1);
        assert!(approx(hit_stop(1.0, false), 1.0));
        let mut c = Config::default();
        assert!(approx(c.amp(), 1.0));
        c.preset = 1;
        assert!(c.amp() < 0.6 && c.calm());
        c.preset = 3;
        assert!(c.amp() > 1.3);
        c.preset = 0;
        assert!(c.off());
        c.preset = 2;
        c.reduced = true;
        assert!(c.amp() < 0.5 && c.calm());
        c.reduced = false;
        c.intensity = 1.5;
        assert!(approx(c.amp(), 1.5));
        c.intensity = 0.5;
        assert!(approx(c.amp(), 0.5));
    }

    #[test]
    fn mine_styles_react_per_hit_and_settle() {
        // Pulse incha no meio do golpe e volta.
        let mid = mine_pose(500.0, 120.0, 4, MineStyle::Pulse, 1.0, 1.0, 1.0);
        assert!(mid.sx > 1.08, "pulse {}", mid.sx);
        let after = mine_pose(900.0, 400.0, 4, MineStyle::Pulse, 1.0, 1.0, 1.0);
        assert!(after.sx < 1.03);
        // Shake treme logo após o golpe e para depois.
        let mut shook = false;
        for age in (0..200).step_by(10) {
            shook |= mine_pose(0.0, age as f32, 1, MineStyle::Shake, 1.0, 1.0, 1.0)
                .tilt_z
                .abs()
                > 0.03;
        }
        assert!(shook);
        let still = mine_pose(0.0, 900.0, 1, MineStyle::Shake, 1.0, 1.0, 1.0);
        assert!(still.tilt_z.abs() < 0.005);
        // Wobble balança em loop.
        let mut wobbled = false;
        for age in (0..1200).step_by(40) {
            wobbled |= mine_pose(age as f32, 0.0, 1, MineStyle::Wobble, 1.0, 1.0, 1.0)
                .tilt_z
                .abs()
                > 0.05;
        }
        assert!(wobbled);
        // Envelope zero = identidade exata.
        for style in [MineStyle::Pulse, MineStyle::Shake, MineStyle::Wobble] {
            let p = mine_pose(300.0, 100.0, 5, style, 1.5, 1.0, 0.0);
            assert!(approx(p.sx, 1.0) && approx(p.tilt_z, 0.0));
        }
        assert_eq!(mining_env(false, 100.0), None);
        assert_eq!(mining_env(true, 5000.0), Some(0.0));
    }

    #[test]
    fn break_styles_shrink_and_fade() {
        for style in [BreakStyle::Burst, BreakStyle::Twirl] {
            let end = break_pose(1.0, style, 1.0);
            assert!(end.sx < 0.25 && approx(end.alpha, 0.0));
            let start = break_pose(0.0, style, 1.0);
            assert!(approx(start.alpha, 1.0));
        }
        // Burst amassa: achata e espalha no meio.
        let mid = break_pose(0.3, BreakStyle::Burst, 1.0);
        assert!(mid.sy < mid.sx);
        // Twirl gira de verdade.
        assert!(break_pose(0.8, BreakStyle::Twirl, 1.0).yaw > 3.0);
    }

    #[test]
    fn ghost_hop_lands_and_caps_hold() {
        for style in [DropStyle::Hop, DropStyle::Slime, DropStyle::Tumble] {
            assert!(approx(ghost_hop(0.0, style, 1.0), 0.0));
            assert!(approx(ghost_hop(1.0, style, 1.0), 0.0));
            assert!(ghost_hop(0.3, style, 1.0) > 0.05);
        }
        assert!(MAX_ANIMS <= 24 && MAX_MINING <= 6 && MAX_GHOSTS <= 12);
        assert!(MAX_DIST <= 24.0);
        // Velocidade maior = animação mais curta, com piso.
        let mut c = Config::default();
        let base = c.place_ms();
        c.place_speed = 2.0;
        assert!(c.place_ms() < base && c.place_ms() >= 140.0);
        c.place_speed = 0.5;
        assert!(c.place_ms() > base);
    }

    #[test]
    fn classify_and_partner_and_be() {
        assert_eq!(classify_flags(true, false), Some(Kind::Place));
        assert_eq!(classify_flags(false, true), Some(Kind::Break));
        assert_eq!(classify_flags(false, false), None);
        assert_eq!(partner_delta("minecraft:oak_door[half=lower]"), Some([0, 1, 0]));
        assert_eq!(partner_delta("minecraft:stone"), None);
        assert!(be_rendered("minecraft:chest[facing=north]"));
        assert!(!be_rendered("minecraft:stone"));
        assert_eq!(chip_sprite_name("block/stone"), "minecraft:block/stone");
        assert_eq!(chip_sprite_name("mod:block/x"), "mod:block/x");
    }

    #[test]
    fn copy_light_comes_from_neighbours_not_inside_the_block() {
        // Célula opaca escura (0,0) cercada de céu aberto: a cópia usa a
        // luz dos vizinhos, igual ao bloco assentado — sem sombra.
        let light = brightest_light(&[(0, 0), (0, 15), (0, 14), (3, 15), (0, 15), (0, 15), (0, 15)]);
        assert_eq!((light.block, light.sky), (3, 15));
        // Caverna com tocha ao lado: vale o maior canal de cada tipo.
        let light = brightest_light(&[(0, 0), (9, 0), (0, 0), (11, 0), (0, 0), (0, 0), (0, 0)]);
        assert_eq!((light.block, light.sky), (11, 0));
        // Fora da faixa é preso em 0..=15, nunca inválido.
        let light = brightest_light(&[(99, 99)]);
        assert_eq!((light.block, light.sky), (15, 15));
    }

    #[test]
    fn hit_stop_and_drop_fall_are_smooth() {
        // Hit-stop: extremos fixos, monotônico, sem salto de velocidade
        // (amostras vizinhas nunca diferem mais que o passo cru × 1,5).
        assert!(approx(hit_stop(0.0, false), 0.0));
        assert!(approx(hit_stop(1.0, false), 1.0));
        let mut prev = 0.0_f32;
        for i in 1..=200 {
            let t = i as f32 / 200.0;
            let v = hit_stop(t, false);
            assert!(v >= prev && v - prev <= 0.0075, "tranco em t={t}");
            prev = v;
        }
        assert!(approx(hit_stop(0.2, true), 0.2)); // calmo: sem hit-stop
        // Drop: altura contínua no contato e assentamento exato no fim.
        let before = place_pose(0.575, PlaceStyle::Drop, 1.0, true);
        let after = place_pose(0.585, PlaceStyle::Drop, 1.0, true);
        assert!((before.off[1] - after.off[1]).abs() < 0.02);
        assert!((before.sy - after.sy).abs() < 0.03);
        let end = place_pose(1.0, PlaceStyle::Drop, 1.0, false);
        assert!(approx(end.sx, 1.0) && approx(end.sy, 1.0) && approx(end.off[1], 0.0));
        // Twirl assenta exato, sem giro residual.
        let end = place_pose(1.0, PlaceStyle::Twirl, 1.0, false);
        assert!(approx(end.yaw, 0.0) && approx(end.sx, 1.0) && approx(end.off[1], 0.0));
    }

    #[test]
    fn burst_stays_small_at_the_block_base() {
        // v0.1.7: meio-termo — maior que a v0.1.6 discreta demais
        // (0,72 × escala 0,7 ao colocar), sem voltar à v0.1.5
        // gigante: altura na base em torno de meio bloco, largura
        // abaixo de 2 blocos, bloco girando sempre visível.
        let (peak, _) = burst_envelope(0.55);
        assert!(peak <= 1.0, "peak {peak}");
        let size = BURST_SIZE * 0.88 * peak; // escala padrão ao colocar
        let height = size * BURST_FLAT;
        assert!(height > 0.35 && height < 0.6, "height {height}");
        assert!(size * 2.4 < 2.0, "largura {}", size * 2.4);
        // Ao quebrar (escala 1,0) cresce um pouco mais, ainda contido.
        let break_height = BURST_SIZE * 1.0 * peak * BURST_FLAT;
        assert!(break_height < 0.65, "break height {break_height}");
        assert_eq!(Config::default().particle_style, ParticleStyle::Pixel);
    }

    #[test]
    fn remesh_budget_coalesces_and_restores_first() {
        let mut budget = RemeshBudget::default();
        budget.request_cell([8, 72, 8], false);
        budget.request_cell([9, 72, 8], false);
        assert!(budget.take_ready(0).is_empty()); // esconder espera coalescer
        let ready = budget.take_ready(100);
        assert_eq!(ready.len(), 1);
        budget.request_cell([8, 72, 8], true);
        assert_eq!(budget.take_ready(250).len(), 1); // restaurar não espera teto
        // Esconder prioritário sai no mesmo tick, mesmo logo após um envio
        // na mesma seção (sem isso o bloco parado aparece junto do giro).
        budget.request_cell([8, 72, 8], true);
        assert_eq!(budget.take_ready(251).len(), 1);
    }
}
