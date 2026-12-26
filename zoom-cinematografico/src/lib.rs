//! Zoom Cinematográfico: zoom estilo câmera profissional para o Starling.
//!
//! Segure o botão de zoom (tecla **Z** por padrão, configurável em
//! Options > Controls; no celular, um botão de toque personalizado segurando
//! a tecla Z faz o mesmo papel) e a imagem aproxima suavemente, como a lente
//! de uma câmera profissional fechando a abertura: as lâminas da íris giram e
//! fecham sincronizadas com a transição, uma vinheta escurece as bordas e
//! marcas de foco aparecem no centro. Solte o botão e a lente abre de volta,
//! com a mesma suavidade. É só visual e só do cliente: não muda nenhuma
//! regra do jogo e funciona em qualquer servidor.
//!
//! Como funciona por dentro:
//! - `register` declara as configurações e a tecla de zoom (registro
//!   idempotente: registrar duas vezes é recusado).
//! - `client_setup` resolve o handle da tecla uma vez.
//! - O progresso do zoom (0 = aberto, 1 = fechado no máximo) avança pelo
//!   relógio do jogo em quem chamar primeiro a cada frame — `compute_fov`
//!   (que estreita o campo de visão) ou a camada de HUD (que desenha a
//!   lente) —, então os dois ficam sempre sincronizados.
//! - A ampliação é geométrica (exponencial no progresso suavizado), que é
//!   como uma lente de verdade se comporta: sem tranco no começo nem no fim.

use mod_api::{
    ClientHost, ClientSetupContext, ClientSetupEvent, ClientTickPostEvent, ComputeFovEvent,
    DrawContext, GuiLayerPlacement, Hooks, HudMode, KeyConflictContext, KeyRegistration,
    ModKeyMappingRef, RegisterGuiLayersEvent, Registrar, RegistrationContext, SettingKey,
    SettingSpec,
};
use std::sync::{Arc, Mutex};

/// Id do mod, como no `sunrise-mod.toml` (dono da tecla e das configurações).
const MOD_ID: &str = "zoom_cinematografico";
/// Id local da tecla de zoom.
const KEY_ID: &str = "zoom";
/// Duração base da transição (fechar ou abrir) na velocidade 1x, em segundos.
const BASE_SECONDS: f32 = 0.45;
/// Lâminas da íris desenhada.
const BLADES: usize = 9;

/// Configurações lidas do jogo, com os padrões do registro.
#[derive(Clone, Copy)]
struct Config {
    /// Ampliação máxima (2x a 8x).
    strength: f32,
    /// Multiplicador da velocidade da transição (0,5x a 2x).
    speed: f32,
    /// Desenhar a íris e as marcas de foco.
    lens: bool,
    /// Desenhar a vinheta nas bordas.
    vignette: bool,
    /// Alternar a cada toque em vez de segurar.
    toggle: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            strength: 4.0,
            speed: 1.0,
            lens: true,
            vignette: true,
            toggle: false,
        }
    }
}

/// Chaves das configurações, pedidas no registro.
#[derive(Clone, Copy, Default)]
struct SettingKeys {
    strength: Option<SettingKey>,
    speed: Option<SettingKey>,
    lens: Option<SettingKey>,
    vignette: Option<SettingKey>,
    toggle: Option<SettingKey>,
}

#[derive(Default)]
struct Inner {
    /// `Some` depois do primeiro registro (guarda de idempotência).
    settings: Option<SettingKeys>,
    /// Handle da tecla, resolvido no `client_setup`.
    key: Option<ModKeyMappingRef>,
    /// Progresso do zoom: 0 = lente aberta, 1 = zoom no máximo.
    progress: f32,
    /// Última leitura do relógio do jogo (ms), para o avanço por frame.
    last_ms: Option<u64>,
    /// A tecla estava segurada na última leitura (detecção de toque).
    was_held: bool,
    /// Estado ligado no modo alternar.
    toggled_on: bool,
    /// Última configuração lida (a camada de HUD desenha com ela).
    config: Config,
}

#[derive(Default)]
struct Mod {
    inner: Arc<Mutex<Inner>>,
}

impl Mod {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // Um panic em outro hook não deve derrubar este: recupera o estado.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Lê as configurações atuais do jogo (padrões se algo faltar).
fn read_config(keys: &SettingKeys, host: &dyn ClientHost) -> Config {
    let d = Config::default();
    Config {
        strength: keys
            .strength
            .and_then(|k| host.setting_f64(k).ok())
            .map(|v| v as f32)
            .unwrap_or(d.strength)
            .clamp(2.0, 8.0),
        speed: keys
            .speed
            .and_then(|k| host.setting_f64(k).ok())
            .map(|v| v as f32)
            .unwrap_or(d.speed)
            .clamp(0.5, 2.0),
        lens: keys
            .lens
            .and_then(|k| host.setting_bool(k).ok())
            .unwrap_or(d.lens),
        vignette: keys
            .vignette
            .and_then(|k| host.setting_bool(k).ok())
            .unwrap_or(d.vignette),
        toggle: keys
            .toggle
            .and_then(|k| host.setting_bool(k).ok())
            .unwrap_or(d.toggle),
    }
}

/// Avança o progresso do zoom até agora e devolve (progresso, configuração).
///
/// Chamado por `compute_fov`, pela camada de HUD e pelo tick do cliente;
/// o relógio compartilhado garante que o tempo de cada frame conte uma vez
/// só, então a lente desenhada e o campo de visão andam juntos.
fn advance(inner: &Arc<Mutex<Inner>>, host: &dyn ClientHost) -> (f32, Config) {
    let mut st = inner.lock().unwrap_or_else(|e| e.into_inner());
    let Some(keys) = st.settings else {
        return (0.0, st.config);
    };
    let config = read_config(&keys, host);
    st.config = config;

    // Resolve a tecla tardiamente também: se o `client_setup` não a pegou
    // (roster trocado), tenta de novo aqui em vez de ficar sem botão.
    if st.key.is_none() {
        st.key = host.mod_key_mapping(MOD_ID, KEY_ID).ok();
    }
    let held = st
        .key
        .and_then(|key| key.is_down(host).ok())
        .unwrap_or(false);
    if config.toggle && held && !st.was_held {
        st.toggled_on = !st.toggled_on;
    }
    st.was_held = held;
    let want_zoom = host.playing() && if config.toggle { st.toggled_on } else { held };

    let now = host.millis();
    let dt = match st.last_ms {
        // Teto de 100 ms: voltar de uma pausa/menu não dá um salto.
        Some(last) => (now.saturating_sub(last) as f32 / 1000.0).min(0.1),
        None => 0.0,
    };
    st.last_ms = Some(now);
    let step = dt * config.speed / BASE_SECONDS;
    st.progress = if want_zoom {
        (st.progress + step).min(1.0)
    } else {
        (st.progress - step).max(0.0)
    };
    (st.progress, config)
}

/// Suavização do progresso (smoothstep): devagar nas pontas, firme no meio,
/// como o anel de zoom de uma lente girando na mão.
fn eased(progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

/// Ampliação neste progresso: geométrica, de 1x até `strength`.
fn magnification(progress: f32, strength: f32) -> f32 {
    strength.powf(eased(progress))
}

/// Campo de visão (graus) com a ampliação aplicada, como uma lente de
/// verdade: estreita pelo tangente, não dividindo os graus.
fn zoomed_degrees(degrees: f32, progress: f32, strength: f32) -> f32 {
    let mag = magnification(progress, strength);
    if mag <= 1.0 || !degrees.is_finite() {
        return degrees;
    }
    let half = (degrees.clamp(1.0, 179.0) * 0.5).to_radians();
    (2.0 * (half.tan() / mag).atan().to_degrees()).clamp(1.0, 179.0)
}

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        // O registro pode ser chamado mais de uma vez (cliente e servidor
        // integrado): registrar configurações/tecla duas vezes é recusado.
        if self.lock().settings.is_some() {
            return;
        }
        let strength = r
            .register_setting(
                SettingSpec::range(
                    "strength",
                    "zoom_cinematografico.setting.strength",
                    2.0,
                    8.0,
                    0.5,
                    4.0,
                )
                .tooltip("zoom_cinematografico.setting.strength.tooltip"),
            )
            .ok();
        let speed = r
            .register_setting(
                SettingSpec::range(
                    "speed",
                    "zoom_cinematografico.setting.speed",
                    0.5,
                    2.0,
                    0.25,
                    1.0,
                )
                .tooltip("zoom_cinematografico.setting.speed.tooltip"),
            )
            .ok();
        let lens = r
            .register_setting(
                SettingSpec::toggle("lens", "zoom_cinematografico.setting.lens", true)
                    .tooltip("zoom_cinematografico.setting.lens.tooltip"),
            )
            .ok();
        let vignette = r
            .register_setting(
                SettingSpec::toggle(
                    "vignette",
                    "zoom_cinematografico.setting.vignette",
                    true,
                )
                .tooltip("zoom_cinematografico.setting.vignette.tooltip"),
            )
            .ok();
        let toggle = r
            .register_setting(
                SettingSpec::toggle("toggle", "zoom_cinematografico.setting.toggle", false)
                    .tooltip("zoom_cinematografico.setting.toggle.tooltip"),
            )
            .ok();
        r.register_key_mapping(
            KeyRegistration::new(KEY_ID, "key.keyboard.z")
                .label("key.zoom_cinematografico.zoom")
                .category("key.category.zoom_cinematografico")
                .context(KeyConflictContext::InGame),
        );
        self.lock().settings = Some(SettingKeys {
            strength,
            speed,
            lens,
            vignette,
            toggle,
        });
    }

    /// Resolve o handle da tecla uma vez, com o cliente já de pé.
    fn client_setup(&self, host: &mut dyn ClientSetupContext, _event: &mut ClientSetupEvent) {
        let key = host.mod_key_mapping(MOD_ID, KEY_ID).ok();
        if key.is_some() {
            self.lock().key = key;
        }
    }

    /// Estreita o campo de visão conforme o progresso do zoom.
    fn compute_fov(&self, host: &dyn ClientHost, event: &mut ComputeFovEvent) {
        let (progress, config) = advance(&self.inner, host);
        if progress > 0.0 {
            event.degrees = zoomed_degrees(event.degrees, progress, config.strength);
        }
    }

    /// Mantém o progresso andando mesmo sem frame de mundo/HUD (menu aberto
    /// com o zoom ligado, por exemplo: ele abre de volta sozinho).
    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        advance(&self.inner, host);
    }

    /// A camada que desenha a lente por cima de tudo (íris, vinheta, foco).
    fn register_gui_layers(
        &self,
        _cx: &RegistrationContext,
        event: &mut RegisterGuiLayersEvent<'_>,
    ) {
        let inner = Arc::clone(&self.inner);
        event.layers.register(
            "zoom_cinematografico:lens".into(),
            GuiLayerPlacement::AboveAll,
            Box::new(move |host, draw| {
                let (progress, config) = advance(&inner, host);
                if progress <= 0.0 || host.hud_mode() != HudMode::AllVisible {
                    return;
                }
                draw_lens(draw, progress, &config);
            }),
        );
    }
}

/// ARGB com alfa `alpha` (0..=1) sobre um RGB.
fn argb(alpha: f32, rgb: u32) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    (a << 24) | (rgb & 0x00FF_FFFF)
}

/// Ponto do polígono da íris: centro + raio no ângulo dado.
fn iris_point(center: [f32; 2], radius: f32, angle: f32) -> [f32; 2] {
    [
        center[0] + radius * angle.cos(),
        center[1] + radius * angle.sin(),
    ]
}

/// Desenha a lente: vinheta, lâminas da íris, anéis e marcas de foco.
fn draw_lens(draw: &mut dyn DrawContext, progress: f32, config: &Config) {
    let [w, h] = draw.size();
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let e = eased(progress);
    let center = [w * 0.5, h * 0.5];
    let half_diag = (center[0] * center[0] + center[1] * center[1]).sqrt();

    if config.vignette {
        draw_vignette(draw, w, h, e);
    }
    if !config.lens {
        return;
    }

    // A íris fecha de fora da tela (1,45x a meia-diagonal: invisível) até
    // 0,86x no zoom máximo, girando um pouco como lâminas de verdade.
    let radius = half_diag * (1.45 - 0.59 * e);
    let rotation = e * 0.35;
    let blade_alpha = 0.88 * (e * 1.6).min(1.0);
    let outer = half_diag * 1.6;
    for i in 0..BLADES {
        let a0 = rotation + (i as f32) * std::f32::consts::TAU / BLADES as f32;
        let a1 = rotation + ((i + 1) as f32) * std::f32::consts::TAU / BLADES as f32;
        // Cada lâmina: da corda do polígono interno até fora da tela.
        draw.quad(
            [
                iris_point(center, radius, a0),
                iris_point(center, radius, a1),
                iris_point(center, outer, a1),
                iris_point(center, outer, a0),
            ],
            argb(blade_alpha, 0x000000),
        );
        // Fio de luz na borda da lâmina, como o reflexo no metal.
        let edge = radius * 0.995;
        draw.quad(
            [
                iris_point(center, edge, a0),
                iris_point(center, edge, a1),
                iris_point(center, radius, a1),
                iris_point(center, radius, a0),
            ],
            argb(0.35 * e, 0x9ADBE8),
        );
    }
    // Dois anéis finos dentro da abertura, girando ao contrário devagar.
    for (scale, alpha) in [(0.97_f32, 0.28_f32), (0.90, 0.16)] {
        let ring_r = radius * scale;
        let thick = (h * 0.004).max(1.0);
        for i in 0..BLADES * 2 {
            let a0 = -rotation * 0.6 + (i as f32) * std::f32::consts::TAU / (BLADES * 2) as f32;
            let a1 =
                -rotation * 0.6 + ((i + 1) as f32) * std::f32::consts::TAU / (BLADES * 2) as f32;
            draw.quad(
                [
                    iris_point(center, ring_r, a0),
                    iris_point(center, ring_r, a1),
                    iris_point(center, ring_r + thick, a1),
                    iris_point(center, ring_r + thick, a0),
                ],
                argb(alpha * e, 0xFFFFFF),
            );
        }
    }

    draw_focus_marks(draw, center, h, e);

    // Leitura da lente no rodapé, como o visor de uma câmera: "4.0x".
    if e > 0.6 {
        let mag = magnification(progress, config.strength);
        let label = format!("{mag:.1}x");
        let tw = draw.text_width(&label);
        draw.text(
            &label,
            [center[0] - tw * 0.5, h - h * 0.09],
            argb(0.75 * e, 0xFFFFFF),
            true,
        );
    }
}

/// Vinheta suave nas quatro bordas (gradientes e faixas).
fn draw_vignette(draw: &mut dyn DrawContext, w: f32, h: f32, e: f32) {
    let depth = h * 0.22;
    let dark = argb(0.55 * e, 0x000000);
    let clear = argb(0.0, 0x000000);
    // Cima e baixo: gradiente vertical direto.
    draw.fill_gradient([0.0, 0.0, w, depth], dark, clear);
    draw.fill_gradient([0.0, h - depth, w, depth], clear, dark);
    // Laterais: faixas verticais com alfa decrescente para dentro.
    let strips = 14;
    let side = w * 0.16;
    for i in 0..strips {
        let t = i as f32 / strips as f32;
        let alpha = 0.50 * e * (1.0 - t) * (1.0 - t);
        let x = side * t;
        let sw = side / strips as f32 + 1.0;
        draw.fill([x, 0.0, sw, h], argb(alpha, 0x000000));
        draw.fill([w - x - sw, 0.0, sw, h], argb(alpha, 0x000000));
    }
}

/// Marcas de foco: quatro cantos de um quadro no centro, estilo visor.
fn draw_focus_marks(draw: &mut dyn DrawContext, center: [f32; 2], h: f32, e: f32) {
    let half = h * 0.16;
    let arm = h * 0.045;
    let thick = (h * 0.004).max(1.0);
    let color = argb(0.65 * e, 0xFFFFFF);
    for sx in [-1.0_f32, 1.0] {
        for sy in [-1.0_f32, 1.0] {
            let x = center[0] + sx * half;
            let y = center[1] + sy * half;
            // Braço horizontal e vertical do canto.
            draw.fill(
                [x.min(x - sx * arm), y - thick * 0.5, arm, thick],
                color,
            );
            draw.fill(
                [x - thick * 0.5, y.min(y - sy * arm), thick, arm],
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_starts_and_ends_at_the_configured_magnification() {
        assert!((magnification(0.0, 4.0) - 1.0).abs() < 1e-6);
        assert!((magnification(1.0, 4.0) - 4.0).abs() < 1e-6);
        assert!((magnification(1.0, 8.0) - 8.0).abs() < 1e-6);
    }

    #[test]
    fn zoom_is_smooth_and_monotonic() {
        let mut prev = magnification(0.0, 4.0);
        for i in 1..=20 {
            let mag = magnification(i as f32 / 20.0, 4.0);
            assert!(mag > prev, "passo {i}");
            prev = mag;
        }
        // Devagar nas pontas: o primeiro e o último passo são os menores.
        let first = magnification(0.05, 4.0) - magnification(0.0, 4.0);
        let middle = magnification(0.55, 4.0) - magnification(0.5, 4.0);
        let last = magnification(1.0, 4.0) - magnification(0.95, 4.0);
        assert!(first < middle && last < middle);
    }

    #[test]
    fn fov_narrows_like_a_lens() {
        // Sem progresso, nada muda.
        assert_eq!(zoomed_degrees(70.0, 0.0, 4.0), 70.0);
        // 4x sobre 70 graus: perto de 20 graus (pela tangente, não 70/4).
        let zoomed = zoomed_degrees(70.0, 1.0, 4.0);
        assert!((zoomed - 19.9).abs() < 0.5, "{zoomed}");
        // Sempre dentro do que o jogo aceita.
        assert!(zoomed_degrees(179.0, 1.0, 8.0) >= 1.0);
        assert!(zoomed_degrees(30.0, 1.0, 8.0) < 30.0);
    }

    #[test]
    fn iris_radius_closes_from_offscreen() {
        // Espelha a fórmula do desenho: aberta fora da tela, fechada dentro.
        let open = 1.45_f32;
        let closed = 1.45 - 0.59;
        assert!(open > 1.0 && closed < 1.0 && closed > 0.7);
    }
}
