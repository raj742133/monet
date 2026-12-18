//! Material 3 Expressive motion: springs instead of fixed-duration curves.
//!
//! Tokens follow the M3 Expressive motion scheme: spatial springs (position,
//! size, shape) overshoot a little; effects springs (colour, opacity) don't.

use eframe::egui::{self, Id};

#[derive(Clone, Copy)]
pub struct Spring {
    pub stiffness: f32,
    pub damping: f32,
}

/// Expressive fast spatial: small components, toggles, shape morphs.
pub const FAST: Spring = Spring { stiffness: 1400.0, damping: 0.6 };
/// Expressive default spatial: panels, cards.
pub const DEFAULT: Spring = Spring { stiffness: 700.0, damping: 0.8 };
/// Expressive slow spatial: large surfaces entering the screen.
pub const SLOW: Spring = Spring { stiffness: 300.0, damping: 0.85 };
/// Effects: colour and opacity, no overshoot.
pub const EFFECTS: Spring = Spring { stiffness: 1600.0, damping: 1.0 };

#[derive(Clone, Copy)]
struct State {
    x: f32,
    v: f32,
}

/// Moves a value toward `target` on a spring and returns it. The first call
/// starts at the target.
pub fn spring(ctx: &egui::Context, id: Id, target: f32, s: Spring) -> f32 {
    let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.05);
    let mut st = ctx.data(|d| d.get_temp::<(f32, f32)>(id)).map(|(x, v)| State { x, v }).unwrap_or(State { x: target, v: 0.0 });
    let omega = s.stiffness.sqrt();
    let c = 2.0 * s.damping * omega;
    // Semi-implicit Euler in small steps stays stable at these stiffnesses.
    let steps = 8;
    let h = dt / steps as f32;
    for _ in 0..steps {
        let a = -s.stiffness * (st.x - target) - c * st.v;
        st.v += a * h;
        st.x += st.v * h;
    }
    let settled = (st.x - target).abs() < 0.0005 && st.v.abs() < 0.005;
    if settled {
        st = State { x: target, v: 0.0 };
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (st.x, st.v)));
    st.x
}

/// Jumps a spring to a value (no animation).
pub fn snap(ctx: &egui::Context, id: Id, value: f32) {
    ctx.data_mut(|d| d.insert_temp(id, (value, 0.0f32)));
}
