//! Дизайн-токены макета (PR #72): CSS-переменные на `:root`.
//!
//! Значения в стилях берутся как `var(--gold)` и т. д.; Rust-константы `var::*`
//! нужны там, где строку декларации собирают через `format!`.

use super::engine::global;

/// Имена переменных для `format!`-деклараций: `format!("color:{}", var::GOLD)`.
#[allow(dead_code)] // используются по мере перекраски в B1.2
pub(crate) mod var {
    pub(crate) const GOLD: &str = "var(--gold)";
    pub(crate) const GOLD_2: &str = "var(--gold-2)";
    pub(crate) const CREAM: &str = "var(--cream)";
    pub(crate) const BG: &str = "var(--bg)";
    pub(crate) const BG_DEEP: &str = "var(--bg-deep)";
    pub(crate) const INK: &str = "var(--ink)";
    pub(crate) const MUTED: &str = "var(--muted)";
    pub(crate) const LINE: &str = "var(--line)";
    pub(crate) const RUBY: &str = "var(--ruby)";
    pub(crate) const RADIUS: &str = "var(--r)";
}

pub(crate) fn install() {
    global(
        ":root",
        "color-scheme:dark;\
         --gold:#e8c77b;--gold-2:#c69a4c;--cream:#fff5dc;\
         --bg:#0b2a24;--bg-deep:#04100d;--ink:#24352a;\
         --muted:#b4c8ba;--line:#d8b96d55;--ruby:#e5546b;--r:22px",
    );
}
