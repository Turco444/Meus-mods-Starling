//! Câmera na Mão — câmera de mão cinematográfica para o Starling 0.9.3.
//!
//! Reimplementação ORIGINAL, com código próprio, do comportamento público
//! do Handycam (autor vercim, LGPL-3.0-only, https://modrinth.com/mod/handycam):
//! a câmera se comporta como segurada na mão — balança ao andar e correr,
//! inclina ao acelerar e ao andar de lado, respira e deriva parada,
//! acompanha a virada com inércia (lead/lag), mergulha ao agachar, dá um
//! tranco ao pular e ao cair, balança ao comer, chuta ao acertar golpe,
//! treme ao tomar dano, recua ao soltar a flecha e sente a onda de
//! explosões e raios próximos. Cada efeito tem liga/desliga e slider de
//! intensidade próprios, como no original; os padrões são sutis, calibrados
//! para não enjoar no celular. Nada do código ou dos assets do jar foi
//! copiado — só metadados públicos (nome, autor, licença, opções).
//!
//! Como funciona: o tick do cliente amostra o jogador local (velocidade,
//! chão/ar, sprint, agachar, vida, item em uso, olhar) e detecta eventos
//! (pulo, queda, dano, arco); sons próximos denunciam explosão/raio e o
//! hook de ataque denuncia o golpe. A simulação roda por frame em
//! `compute_camera_angles` com molas amortecidas e ruído determinístico de
//! baixa frequência (sem tremedeira), somando deslocamentos pequenos de
//! yaw/pitch/roll e de posição (`camera_position`), sempre com tetos de
//! conforto. Desliga suave em menus, com HUD escondido (F1/cinema) e — por
//! padrão — fora da 1ª pessoa e voando no criativo, para não brigar com o
//! Zoom Cinematográfico, o Replay Vivo e o Lembrança. Só cliente, só
//! visual: nenhum item registrado, nenhuma tecla.

use mod_api::{
    CameraPositionEvent, CameraType, ClientAttackTargetEvent, ClientHost, ClientTickPostEvent,
    ComputeCameraAnglesEvent, ComputeFovEvent, Hooks, HudMode, PlaySoundEvent, Registrar,
    RegistrationContext, SettingKey, SettingSpec,
};
use std::sync::{Arc, Mutex};

/// Efeitos com liga/desliga + intensidade próprios, na ordem da tabela.
const FX_IDS: [&str; 15] = [
    "forward", "strafe", "breath", "idle", "walk", "jump", "landing", "crouch", "sway", "eat",
    "hit", "damage", "bow", "explosion", "lightning",
];
const FORWARD: usize = 0;
const STRAFE: usize = 1;
const BREATH: usize = 2;
const IDLE: usize = 3;
const WALK: usize = 4;
const JUMP: usize = 5;
const LANDING: usize = 6;
const CROUCH: usize = 7;
const SWAY: usize = 8;
const EAT: usize = 9;
const HIT: usize = 10;
const DAMAGE: usize = 11;
const BOW: usize = 12;
const EXPLOSION: usize = 13;
const LIGHTNING: usize = 14;

/// Tetos de conforto (graus / blocos), valem mesmo com tudo no máximo.
const MAX_ROLL: f32 = 4.0;
const MAX_PITCH: f32 = 3.5;
const MAX_YAW: f32 = 2.5;
const MAX_POS: f32 = 0.09;

#[derive(Clone, Copy)]
struct Config {
    enabled: bool,
    global: f32,
    third_person: bool,
    second_person: bool,
    creative_flight_off: bool,
    sprint_boost: f32,
    idle_frequency: f32,
    hand_tremor: f32,
    explosion_distance: f32,
    reduce_in_zoom: bool,
    /// true = lead (adianta), false = lag (atrasa).
    sway_lead: bool,
    fx_on: [bool; 15],
    fx_amt: [f32; 15],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            global: 1.0,
            // Padrão nosso (o do original não é público): só 1ª pessoa, para
            // não tremer a câmera do Replay Vivo/Lembrança em 3ª pessoa.
            third_person: false,
            second_person: false,
            creative_flight_off: true,
            sprint_boost: 1.0,
            idle_frequency: 1.0,
            hand_tremor: 0.5,
            explosion_distance: 32.0,
            reduce_in_zoom: true,
            sway_lead: true,
            fx_on: [true; 15],
            fx_amt: [1.0; 15],
        }
    }
}

impl Config {
    /// Força efetiva de um efeito (0 se desligado).
    fn fx(&self, i: usize) -> f32 {
        if self.fx_on[i] {
            self.fx_amt[i].clamp(0.0, 2.0)
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy, Default)]
struct SettingKeys {
    enabled: Option<SettingKey>,
    global: Option<SettingKey>,
    third_person: Option<SettingKey>,
    second_person: Option<SettingKey>,
    creative_flight_off: Option<SettingKey>,
    sprint_boost: Option<SettingKey>,
    idle_frequency: Option<SettingKey>,
    hand_tremor: Option<SettingKey>,
    explosion_distance: Option<SettingKey>,
    reduce_in_zoom: Option<SettingKey>,
    sway_direction: Option<SettingKey>,
    fx_on: [Option<SettingKey>; 15],
    fx_amt: [Option<SettingKey>; 15],
}

/// Mola amortecida de um eixo: persegue o alvo sem tranco nem overshoot
/// grande. `stiff` ~ rapidez, `damp` ~ amortecimento (1 = crítico-ish).
#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32, stiff: f32, damp: f32) {
        let dt = dt.clamp(0.0, 0.05);
        // Subpassos para a mola não explodir em frame longo.
        let n = 3;
        let h = dt / n as f32;
        for _ in 0..n {
            let a = stiff * (target - self.x) - damp * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
        if !self.x.is_finite() || !self.v.is_finite() {
            *self = Spring::default();
        }
    }
    fn kick(&mut self, impulse: f32) {
        self.v += impulse;
    }
}

/// Ruído determinístico suave em [-1, 1]: soma de senos de frequências
/// incomensuráveis. Baixa frequência = deriva de mão, não tremedeira.
fn noise(t: f32, seed: f32) -> f32 {
    let a = (t * 1.31 + seed * 7.13).sin();
    let b = (t * 2.17 + seed * 3.71 + 1.3).sin();
    let c = (t * 3.89 + seed * 9.37 + 4.1).sin();
    (a + 0.55 * b + 0.28 * c) / 1.83
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn approach(current: f32, target: f32, dt: f32, rate: f32) -> f32 {
    let k = 1.0 - (-rate.max(0.0) * dt.clamp(0.0, 0.25)).exp();
    current + (target - current) * k
}

/// Item em uso, classificado pelo id (o que a API expõe no cliente).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Using {
    None,
    Eat,
    Bow,
    Other,
}

fn classify_item(id: &str) -> Using {
    let s = id.to_ascii_lowercase();
    if s.contains("bow") || s.contains("crossbow") {
        Using::Bow
    } else if s.contains("shield") || s.contains("spyglass") || s.contains("trident") {
        Using::Other
    } else {
        // Comida/bebida e o resto que se usa segurando: balanço de comer.
        Using::Eat
    }
}

/// Estado amostrado do jogador + simulação da câmera.
struct Inner {
    settings: Option<SettingKeys>,
    config: Config,
    last_config_ms: u64,
    last_frame_ms: Option<u64>,
    time: f32,
    /// Envelope mestre 0..1 (menus/HUD/câmera/voo desligam suave).
    fade: f32,
    /// Escala por zoom (FOV estreito), suavizada.
    zoom_scale: f32,
    // Amostra do jogador (tick).
    present: bool,
    fwd_speed: f32,    // blocos/s para frente (sinalizado)
    strafe_speed: f32, // blocos/s para a direita (sinalizado)
    horiz_speed: f32,
    vy: f32, // blocos/tick, como a API entrega
    on_ground: bool,
    sprint_amt: f32,
    crouch_amt: f32,
    flying: bool,
    creative: bool,
    health: Option<f32>,
    using: Using,
    use_time: f32,
    yaw: f32,
    pitch: f32,
    yaw_rate: f32, // graus/s suavizado
    pitch_rate: f32,
    prev_fwd: f32,
    fwd_accel: f32, // blocos/s² suavizado
    walk_phase: f32,
    walk_amt: f32,
    still_amt: f32,
    fall_peak: f32, // vy mais negativo da queda atual (blocos/tick)
    pos: [f64; 3],
    // Envelopes de evento (decaem exponencial).
    env_jump: f32,
    env_land: f32,
    env_damage: f32,
    env_hit: f32,
    hit_sign: f32,
    env_bow: f32,
    env_boom: f32,
    env_lightning: f32,
    // Molas dos eixos e deslocamento final do frame.
    s_roll: Spring,
    s_pitch: Spring,
    s_yaw: Spring,
    s_pos_y: Spring,
    s_pos_x: Spring,
    out_yaw: f32,
    out_pitch: f32,
    out_roll: f32,
    out_pos: [f32; 3], // direita, cima, frente (blocos)
    out_base_yaw: f32,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            settings: None,
            config: Config::default(),
            last_config_ms: 0,
            last_frame_ms: None,
            time: 0.0,
            fade: 0.0,
            zoom_scale: 1.0,
            present: false,
            fwd_speed: 0.0,
            strafe_speed: 0.0,
            horiz_speed: 0.0,
            vy: 0.0,
            on_ground: true,
            sprint_amt: 0.0,
            crouch_amt: 0.0,
            flying: false,
            creative: false,
            health: None,
            using: Using::None,
            use_time: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            yaw_rate: 0.0,
            pitch_rate: 0.0,
            prev_fwd: 0.0,
            fwd_accel: 0.0,
            walk_phase: 0.0,
            walk_amt: 0.0,
            still_amt: 1.0,
            fall_peak: 0.0,
            pos: [0.0; 3],
            env_jump: 0.0,
            env_land: 0.0,
            env_damage: 0.0,
            env_hit: 0.0,
            hit_sign: 1.0,
            env_bow: 0.0,
            env_boom: 0.0,
            env_lightning: 0.0,
            s_roll: Spring::default(),
            s_pitch: Spring::default(),
            s_yaw: Spring::default(),
            s_pos_y: Spring::default(),
            s_pos_x: Spring::default(),
            out_yaw: 0.0,
            out_pitch: 0.0,
            out_roll: 0.0,
            out_pos: [0.0; 3],
            out_base_yaw: 0.0,
        }
    }
}

#[derive(Default)]
struct Mod {
    inner: Arc<Mutex<Inner>>,
}

impl Mod {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn read_config(keys: &SettingKeys, host: &dyn ClientHost) -> Config {
    let d = Config::default();
    let b = |k: Option<SettingKey>, def: bool| {
        k.and_then(|k| host.setting_bool(k).ok()).unwrap_or(def)
    };
    let f = |k: Option<SettingKey>, def: f32, lo: f32, hi: f32| {
        k.and_then(|k| host.setting_f64(k).ok())
            .map(|v| v as f32)
            .unwrap_or(def)
            .clamp(lo, hi)
    };
    let mut cfg = Config {
        enabled: b(keys.enabled, d.enabled),
        global: f(keys.global, d.global, 0.0, 2.0),
        third_person: b(keys.third_person, d.third_person),
        second_person: b(keys.second_person, d.second_person),
        creative_flight_off: b(keys.creative_flight_off, d.creative_flight_off),
        sprint_boost: f(keys.sprint_boost, d.sprint_boost, 0.0, 2.0),
        idle_frequency: f(keys.idle_frequency, d.idle_frequency, 0.2, 3.0),
        hand_tremor: f(keys.hand_tremor, d.hand_tremor, 0.0, 2.0),
        explosion_distance: f(keys.explosion_distance, d.explosion_distance, 8.0, 64.0),
        reduce_in_zoom: b(keys.reduce_in_zoom, d.reduce_in_zoom),
        sway_lead: keys
            .sway_direction
            .and_then(|k| host.setting_choice(k).ok())
            .map(|v| v == 0)
            .unwrap_or(d.sway_lead),
        fx_on: [true; 15],
        fx_amt: [1.0; 15],
    };
    for i in 0..15 {
        cfg.fx_on[i] = b(keys.fx_on[i], true);
        cfg.fx_amt[i] = f(keys.fx_amt[i], 1.0, 0.0, 2.0);
    }
    cfg
}

/// Simulação por frame: soma os efeitos, passa pelas molas e aplica os
/// tetos. Devolve (yaw, pitch, roll) em graus para somar aos ângulos.
fn simulate(st: &mut Inner, host: &dyn ClientHost) -> (f32, f32, f32) {
    let now = host.millis();
    let dt = match st.last_frame_ms {
        Some(last) => (now.saturating_sub(last) as f32 / 1000.0).clamp(0.0, 0.1),
        None => 0.0,
    };
    st.last_frame_ms = Some(now);
    if dt <= 0.0 {
        return (st.out_yaw, st.out_pitch, st.out_roll);
    }
    st.time += dt;
    let cfg = st.config;

    // Envelope mestre: jogando, HUD visível, pessoa permitida, sem voo
    // criativo (se a opção pedir). Qualquer tela/menu pausa o `playing`.
    let person_ok = match host.camera_type() {
        CameraType::FirstPerson => true,
        CameraType::ThirdPersonBack => cfg.third_person,
        _ => cfg.second_person,
    };
    let want = cfg.enabled
        && cfg.global > 0.0
        && st.present
        && host.playing()
        && host.hud_mode() == HudMode::AllVisible
        && person_ok
        && !(cfg.creative_flight_off && st.flying && st.creative);
    st.fade = approach(st.fade, if want { 1.0 } else { 0.0 }, dt, 6.0);
    let master = st.fade * cfg.global.clamp(0.0, 2.0) * st.zoom_scale;
    if master <= 0.001 {
        st.out_yaw = 0.0;
        st.out_pitch = 0.0;
        st.out_roll = 0.0;
        st.out_pos = [0.0; 3];
        return (0.0, 0.0, 0.0);
    }

    // Envelopes de evento decaem com constantes de tempo próprias.
    let decay = |env: &mut f32, tau: f32| *env *= (-dt / tau).exp();
    decay(&mut st.env_jump, 0.22);
    decay(&mut st.env_land, 0.30);
    decay(&mut st.env_damage, 0.38);
    decay(&mut st.env_hit, 0.16);
    decay(&mut st.env_bow, 0.20);
    decay(&mut st.env_boom, 0.55);
    decay(&mut st.env_lightning, 0.40);

    let t = st.time;
    let walk = st.walk_amt;
    let sprint = st.sprint_amt;
    let still = st.still_amt;
    // Concentração do arco: mirando há um tempo, a deriva some.
    let bow_draw = if st.using == Using::Bow {
        clamp01(st.use_time / 1.0)
    } else {
        0.0
    };
    let calm = still * (1.0 - 0.85 * bow_draw);

    let mut roll = 0.0f32;
    let mut pitch = 0.0f32;
    let mut yaw = 0.0f32;
    let mut pos_y = 0.0f32;
    let mut pos_x = 0.0f32;
    let mut pos_z = 0.0f32;

    // Inclinação frente/trás: aceleração + leve mergulho correndo.
    let a = cfg.fx(FORWARD);
    if a > 0.0 {
        pitch += a * (-st.fwd_accel.clamp(-14.0, 14.0) * 0.055 + sprint * 0.35);
    }
    // Inclinação lateral: inclina para o lado do strafe.
    let a = cfg.fx(STRAFE);
    if a > 0.0 {
        roll += a * (-st.strafe_speed.clamp(-5.0, 5.0) * 0.42);
    }
    // Respiração parado: sobe e desce devagar (~4,2 s por ciclo).
    let a = cfg.fx(BREATH);
    if a > 0.0 {
        let ph = t * std::f32::consts::TAU / 4.2 * cfg.idle_frequency;
        pos_y += a * calm * ph.sin() * 0.011;
        pitch += a * calm * (ph - 0.6).sin() * 0.07;
    }
    // Deriva parado + tremor fino da mão.
    let a = cfg.fx(IDLE);
    if a > 0.0 {
        let f = cfg.idle_frequency;
        yaw += a * calm * noise(t * 0.55 * f, 1.0) * 0.13;
        pitch += a * calm * noise(t * 0.48 * f, 2.0) * 0.10;
        roll += a * calm * noise(t * 0.42 * f, 3.0) * 0.09;
        let tr = cfg.hand_tremor;
        yaw += a * calm * tr * noise(t * 2.6, 4.0) * 0.028;
        pitch += a * calm * tr * noise(t * 2.9, 5.0) * 0.024;
    }
    // Balanço ao andar/correr: fase vem da distância (tick), aqui só forma.
    let a = cfg.fx(WALK);
    if a > 0.0 && walk > 0.01 {
        let boost = 1.0 + sprint * cfg.sprint_boost * 0.9;
        let ph = st.walk_phase;
        pos_y += a * walk * boost * (ph * 2.0).sin().abs() * 0.030 - a * walk * 0.012;
        roll += a * walk * boost * ph.sin() * 0.34;
        pitch += a * walk * boost * (ph * 2.0 + 0.7).sin() * 0.13;
        pos_x += a * walk * ph.sin() * 0.014;
    }
    // Pulo: leve levantar de olhar que assenta.
    let a = cfg.fx(JUMP);
    if a > 0.0 {
        pitch += a * st.env_jump * -0.55;
        pos_y += a * st.env_jump * 0.012;
    }
    // Queda: mergulho proporcional, com ruído curto.
    let a = cfg.fx(LANDING);
    if a > 0.0 {
        pitch += a * st.env_land * 1.15;
        pos_y += a * st.env_land * -0.045;
        roll += a * st.env_land * noise(t * 6.0, 6.0) * 0.35;
    }
    // Agachar: mergulho suave enquanto agachado.
    let a = cfg.fx(CROUCH);
    if a > 0.0 {
        pos_y += a * st.crouch_amt * -0.055;
        pitch += a * st.crouch_amt * 0.30;
    }
    // Inércia ao virar: lead acompanha, lag atrasa; roll na curva.
    let a = cfg.fx(SWAY);
    if a > 0.0 {
        let dir = if cfg.sway_lead { 1.0 } else { -1.0 };
        yaw += a * dir * (st.yaw_rate * 0.016).clamp(-1.1, 1.1);
        pitch += a * dir * (st.pitch_rate * 0.010).clamp(-0.7, 0.7);
        roll += a * dir * (st.yaw_rate * 0.011).clamp(-1.6, 1.6);
    }
    // Comer/beber: balanço de mastigação.
    let a = cfg.fx(EAT);
    if a > 0.0 && st.using == Using::Eat {
        let chew = (t * 6.8).sin();
        roll += a * chew * 0.38;
        pitch += a * (t * 6.8 + 1.1).sin() * 0.20;
        pos_y += a * chew.abs() * 0.008;
    }
    // Golpe acertado: chute curto alternando o lado.
    let a = cfg.fx(HIT);
    if a > 0.0 {
        pitch += a * st.env_hit * -0.42;
        roll += a * st.env_hit * st.hit_sign * 0.30;
        pos_z += a * st.env_hit * 0.018;
    }
    // Dano: tremida de ruído que morre em ~0,4 s.
    let a = cfg.fx(DAMAGE);
    if a > 0.0 && st.env_damage > 0.003 {
        let e = a * st.env_damage;
        yaw += e * noise(t * 7.5, 7.0) * 0.85;
        pitch += e * noise(t * 8.3, 8.0) * 0.75;
        roll += e * noise(t * 6.9, 9.0) * 0.95;
    }
    // Arco: inclinação mirando + recuo ao soltar.
    let a = cfg.fx(BOW);
    if a > 0.0 {
        roll += a * bow_draw * 0.45;
        pitch += a * st.env_bow * -0.85;
        pos_z += a * st.env_bow * -0.030;
        roll += a * st.env_bow * noise(t * 9.0, 10.0) * 0.25;
    }
    // Explosão próxima: onda lenta e larga.
    let a = cfg.fx(EXPLOSION);
    if a > 0.0 && st.env_boom > 0.003 {
        let e = a * st.env_boom;
        yaw += e * noise(t * 3.4, 11.0) * 1.5;
        pitch += e * noise(t * 3.9, 12.0) * 1.3;
        roll += e * noise(t * 3.1, 13.0) * 1.7;
        pos_y += e * noise(t * 4.4, 14.0) * 0.035;
    }
    // Raio próximo: susto curto, mais fino que a explosão.
    let a = cfg.fx(LIGHTNING);
    if a > 0.0 && st.env_lightning > 0.003 {
        let e = a * st.env_lightning;
        yaw += e * noise(t * 9.5, 15.0) * 0.55;
        pitch += e * noise(t * 10.4, 16.0) * 0.45;
        roll += e * noise(t * 8.8, 17.0) * 0.60;
    }

    // Molas: alvos suaves perseguem com rigidez própria por eixo.
    st.s_roll.step(roll * master, dt, 90.0, 13.0);
    st.s_pitch.step(pitch * master, dt, 90.0, 13.0);
    st.s_yaw.step(yaw * master, dt, 70.0, 12.0);
    st.s_pos_y.step(pos_y * master, dt, 110.0, 15.0);
    st.s_pos_x.step(pos_x * master, dt, 110.0, 15.0);

    st.out_roll = st.s_roll.x.clamp(-MAX_ROLL, MAX_ROLL);
    st.out_pitch = st.s_pitch.x.clamp(-MAX_PITCH, MAX_PITCH);
    st.out_yaw = st.s_yaw.x.clamp(-MAX_YAW, MAX_YAW);
    st.out_pos = [
        st.s_pos_x.x.clamp(-MAX_POS, MAX_POS),
        st.s_pos_y.x.clamp(-MAX_POS, MAX_POS),
        (pos_z * master).clamp(-MAX_POS, MAX_POS),
    ];
    st.out_base_yaw = st.yaw;
    (st.out_yaw, st.out_pitch, st.out_roll)
}

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        if self.lock().settings.is_some() {
            return;
        }
        let mut keys = SettingKeys::default();
        let toggle = |r: &mut dyn Registrar, id: &str, def: bool| {
            r.register_setting(
                SettingSpec::toggle(
                    id,
                    &format!("camera_na_mao.setting.{id}"),
                    def,
                )
                .tooltip(&format!("camera_na_mao.setting.{id}.tooltip")),
            )
            .ok()
        };
        let range = |r: &mut dyn Registrar, id: &str, lo: f64, hi: f64, step: f64, def: f64| {
            r.register_setting(
                SettingSpec::range(
                    id,
                    &format!("camera_na_mao.setting.{id}"),
                    lo,
                    hi,
                    step,
                    def,
                )
                .tooltip(&format!("camera_na_mao.setting.{id}.tooltip")),
            )
            .ok()
        };
        keys.enabled = toggle(r, "enabled", true);
        keys.global = range(r, "global", 0.0, 2.0, 0.1, 1.0);
        keys.third_person = toggle(r, "third_person", false);
        keys.second_person = toggle(r, "second_person", false);
        keys.creative_flight_off = toggle(r, "creative_flight_off", true);
        keys.sprint_boost = range(r, "sprint_boost", 0.0, 2.0, 0.1, 1.0);
        keys.idle_frequency = range(r, "idle_frequency", 0.2, 3.0, 0.1, 1.0);
        keys.hand_tremor = range(r, "hand_tremor", 0.0, 2.0, 0.1, 0.5);
        keys.explosion_distance = range(r, "explosion_distance", 8.0, 64.0, 4.0, 32.0);
        keys.reduce_in_zoom = toggle(r, "reduce_in_zoom", true);
        keys.sway_direction = r
            .register_setting(
                SettingSpec::choice(
                    "sway_direction",
                    "camera_na_mao.setting.sway_direction",
                    ["camera_na_mao.sway.lead", "camera_na_mao.sway.lag"],
                    0,
                )
                .tooltip("camera_na_mao.setting.sway_direction.tooltip"),
            )
            .ok();
        for (i, id) in FX_IDS.iter().enumerate() {
            keys.fx_on[i] = toggle(r, id, true);
            keys.fx_amt[i] = range(r, &format!("{id}_amt"), 0.0, 2.0, 0.1, 1.0);
        }
        self.lock().settings = Some(keys);
    }

    /// Amostra o jogador 20x/s e detecta eventos (pulo, queda, dano, arco).
    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        let mut st = self.lock();
        if let Some(keys) = st.settings {
            let now = host.millis();
            if now.saturating_sub(st.last_config_ms) >= 250 {
                st.config = read_config(&keys, host);
                st.last_config_ms = now;
            }
        }
        let Some(player) = host.local_player() else {
            st.present = false;
            return;
        };
        st.present = true;
        let entity = player.entity();
        let vel = entity.delta_movement(host).unwrap_or([0.0; 3]);
        let rot = entity.rotation(host).unwrap_or([st.yaw, st.pitch]);
        let (yaw, pitch) = (rot[0], rot[1]);
        // Velocidade no referencial do olhar: frente e direita.
        let yr = (yaw as f64).to_radians();
        let (sin, cos) = (yr.sin(), yr.cos());
        // Minecraft: yaw 0 = sul (+Z), frente = (-sin, cos) em (x, z).
        let fwd = (-vel[0] * sin + vel[2] * cos) as f32 * 20.0;
        let strafe = (-vel[0] * cos - vel[2] * sin) as f32 * 20.0;
        let horiz = ((vel[0] * vel[0] + vel[2] * vel[2]).sqrt()) as f32 * 20.0;

        let dt = 0.05f32;
        let accel_raw = (fwd - st.prev_fwd) / dt;
        st.prev_fwd = fwd;
        st.fwd_accel = approach(st.fwd_accel, accel_raw.clamp(-30.0, 30.0), dt, 7.0);
        st.fwd_speed = approach(st.fwd_speed, fwd, dt, 10.0);
        st.strafe_speed = approach(st.strafe_speed, strafe, dt, 10.0);
        st.horiz_speed = horiz;

        // Virada: diferença angular pelo caminho curto, virando graus/s.
        let wrap = |d: f32| (d + 540.0) % 360.0 - 180.0;
        st.yaw_rate = approach(st.yaw_rate, wrap(yaw - st.yaw) / dt, dt, 9.0);
        st.pitch_rate = approach(st.pitch_rate, (pitch - st.pitch) / dt, dt, 9.0);
        st.yaw = yaw;
        st.pitch = pitch;

        let was_ground = st.on_ground;
        st.on_ground = entity.on_ground(host).unwrap_or(true);
        st.vy = vel[1] as f32;
        if !st.on_ground {
            st.fall_peak = st.fall_peak.min(st.vy);
            if was_ground && st.vy > 0.28 {
                st.env_jump = 1.0;
            }
        } else {
            if !was_ground && st.fall_peak < -0.32 {
                // Impacto proporcional à velocidade da queda (teto 1,4).
                let strength = ((-st.fall_peak - 0.32) / 0.85).clamp(0.15, 1.4);
                st.env_land = st.env_land.max(strength);
                st.s_pos_y.kick(-strength * 0.55);
            }
            st.fall_peak = 0.0;
        }

        let sprinting = entity.is_sprinting(host).unwrap_or(false);
        st.sprint_amt = approach(
            st.sprint_amt,
            if sprinting && horiz > 3.0 { 1.0 } else { 0.0 },
            dt,
            5.0,
        );
        let crouching = entity.is_crouching(host).unwrap_or(false);
        st.crouch_amt = approach(st.crouch_amt, if crouching { 1.0 } else { 0.0 }, dt, 8.0);
        st.walk_amt = approach(
            st.walk_amt,
            if st.on_ground && horiz > 0.6 {
                clamp01(horiz / 4.3)
            } else {
                0.0
            },
            dt,
            6.0,
        );
        if st.on_ground && horiz > 0.3 {
            // Fase por distância: ~1 ciclo a cada 2,2 blocos andando.
            st.walk_phase += horiz * dt * std::f32::consts::TAU / 2.2;
        }
        st.still_amt = approach(
            st.still_amt,
            if horiz < 0.25 && st.on_ground { 1.0 } else { 0.0 },
            dt,
            3.0,
        );

        if let Some(abilities) = player.abilities(host) {
            st.flying = abilities.flying;
        }
        st.creative = player.is_creative(host).unwrap_or(false);
        st.pos = entity.position(host).unwrap_or(st.pos);

        // Dano: queda de vida entre ticks.
        if let Some(living) = host.living(entity) {
            if let Some(health) = living.health(host) {
                if let Some(prev) = st.health {
                    let drop = prev - health;
                    if drop > 0.05 {
                        st.env_damage = st
                            .env_damage
                            .max((drop / 4.0).clamp(0.35, 1.3));
                    }
                }
                st.health = Some(health);
            }
            // Item em uso: mão + id do item classificam comer vs arco.
            let using_now = match living.used_item_hand(host) {
                Some(hand) => {
                    let id = living
                        .with_hand_item(host, hand, |view| format!("{:?}", view.item()))
                        .unwrap_or_default();
                    classify_item(&id)
                }
                None => Using::None,
            };
            if using_now == st.using && using_now != Using::None {
                st.use_time += dt;
            } else {
                // Soltou o arco depois de mirar: recuo.
                if st.using == Using::Bow && using_now != Using::Bow && st.use_time > 0.15 {
                    st.env_bow = (0.45 + st.use_time * 0.55).clamp(0.45, 1.15);
                }
                st.using = using_now;
                st.use_time = 0.0;
            }
        }
    }

    /// Aplica os deslocamentos de ângulo do frame.
    fn compute_camera_angles(&self, host: &dyn ClientHost, event: &mut ComputeCameraAnglesEvent) {
        let mut st = self.lock();
        let (yaw, pitch, roll) = simulate(&mut st, host);
        event.yaw += yaw;
        event.pitch = (event.pitch + pitch).clamp(-90.0, 90.0);
        event.roll += roll;
    }

    /// Deslocamento de posição (bob/mergulho) no referencial do olhar.
    fn camera_position(&self, _host: &dyn ClientHost, event: &mut CameraPositionEvent<'_>) {
        let st = self.lock();
        if st.out_pos == [0.0; 3] {
            return;
        }
        let yr = (st.out_base_yaw as f64).to_radians();
        let (sin, cos) = (yr.sin(), yr.cos());
        // frente = (-sin, cos); direita = (-cos, -sin) em (x, z).
        let (right, up, fwd) = (
            st.out_pos[0] as f64,
            st.out_pos[1] as f64,
            st.out_pos[2] as f64,
        );
        let dx = -cos * right - sin * fwd;
        let dz = -sin * right + cos * fwd;
        let cur = event.position.coordinates();
        event.position.set([
            Some(cur[0] + dx),
            Some(cur[1] + up),
            Some(cur[2] + dz),
        ]);
    }

    /// FOV bem estreito = zoom/luneta: reduz a tremida (aproximação —
    /// depende da ordem dos listeners; declarado no README).
    fn compute_fov(&self, _host: &dyn ClientHost, event: &mut ComputeFovEvent) {
        let mut st = self.lock();
        let target = if st.config.reduce_in_zoom && event.degrees < 52.0 {
            0.35
        } else {
            1.0
        };
        st.zoom_scale = approach(st.zoom_scale, target, 0.016, 8.0);
    }

    /// Golpe corpo a corpo: chute da câmera.
    fn client_attack_target(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientAttackTargetEvent<'_>,
    ) -> mod_api::Flow {
        let mut st = self.lock();
        st.env_hit = 1.0;
        st.hit_sign = -st.hit_sign;
        mod_api::Flow::Continue
    }

    /// Explosão/raio próximos denunciados pelo som, com distância.
    fn play_sound(&self, _host: &mut dyn ClientHost, event: &mut PlaySoundEvent<'_>) {
        if !event.starting {
            return;
        }
        let sound = event.original;
        let id = sound.identifier.as_str();
        let is_boom = id.contains("explode");
        let is_lightning = id.contains("lightning_bolt.thunder");
        let is_hit = id.contains("entity.player.attack.");
        if !is_boom && !is_lightning && !is_hit {
            return;
        }
        let mut st = self.lock();
        if is_hit {
            st.env_hit = st.env_hit.max(0.8);
            return;
        }
        let dx = sound.position[0] - st.pos[0];
        let dy = sound.position[1] - st.pos[1];
        let dz = sound.position[2] - st.pos[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt() as f32;
        let max = st.config.explosion_distance.max(1.0);
        if dist > max {
            return;
        }
        let strength = (1.0 - dist / max).clamp(0.0, 1.0);
        if is_boom {
            st.env_boom = st.env_boom.max(0.25 + strength * 1.05);
        } else {
            st.env_lightning = st.env_lightning.max(0.2 + strength * 0.8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_bounded_and_smooth() {
        let mut prev = noise(0.0, 1.0);
        for i in 1..2000 {
            let v = noise(i as f32 * 0.016, 1.0);
            assert!(v.abs() <= 1.0, "{v}");
            assert!((v - prev).abs() < 0.08, "salto {prev} -> {v}");
            prev = v;
        }
    }

    #[test]
    fn spring_settles_without_exploding() {
        let mut s = Spring::default();
        for _ in 0..600 {
            s.step(2.0, 1.0 / 60.0, 90.0, 13.0);
            assert!(s.x.is_finite() && s.x.abs() < 3.0);
        }
        assert!((s.x - 2.0).abs() < 0.01, "{}", s.x);
        // Frame longo (volta de menu) não explode a mola.
        s.step(-2.0, 0.1, 90.0, 13.0);
        assert!(s.x.is_finite() && s.x.abs() < 4.0);
    }

    #[test]
    fn defaults_are_subtle_and_complete() {
        let c = Config::default();
        assert!(c.enabled && c.global == 1.0);
        assert!(!c.third_person && !c.second_person);
        assert!(c.creative_flight_off && c.sway_lead);
        for i in 0..15 {
            assert_eq!(c.fx(i), 1.0, "efeito {i}");
        }
        let mut off = c;
        off.fx_on[WALK] = false;
        assert_eq!(off.fx(WALK), 0.0);
        off.fx_amt[WALK] = 9.0;
        off.fx_on[WALK] = true;
        assert_eq!(off.fx(WALK), 2.0, "intensidade tem teto");
    }

    #[test]
    fn comfort_caps_hold_at_maximum() {
        // Mesmo somando tudo no talo, os tetos seguram o deslocamento.
        let roll = (3.0f32 + 2.0 + 1.7).clamp(-MAX_ROLL, MAX_ROLL);
        assert_eq!(roll, MAX_ROLL);
        assert!(MAX_ROLL <= 4.0 && MAX_PITCH <= 3.5 && MAX_POS <= 0.09);
    }

    #[test]
    fn item_classification() {
        assert_eq!(classify_item("minecraft:bow"), Using::Bow);
        assert_eq!(classify_item("minecraft:crossbow"), Using::Bow);
        assert_eq!(classify_item("minecraft:cooked_beef"), Using::Eat);
        assert_eq!(classify_item("minecraft:shield"), Using::Other);
        assert_eq!(classify_item("minecraft:spyglass"), Using::Other);
    }

    #[test]
    fn landing_strength_scales_with_fall() {
        let strength = |peak: f32| ((-peak - 0.32) / 0.85).clamp(0.15, 1.4);
        assert!(strength(-0.4) < strength(-0.9));
        assert!(strength(-0.9) < strength(-1.6));
        assert_eq!(strength(-3.0), 1.4);
    }
}
