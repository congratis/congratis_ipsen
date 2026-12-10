//! Глобальные базовые правила: элементы (`body`, `h1`, `label`, `input`…), `@keyframes`.

use super::engine::{at_rule, global};

/// Вертикальный отступ дорожки скроллбара от краёв контейнера: не меньше самого
/// большого `border-radius` прокручиваемых контейнеров (26px), чтобы ползунок
/// не упирался в скруглённые углы.
const SCROLLBAR_INSET_PX: u32 = 24;

/// Единый узкий золотой скроллбар для всего проекта. Per-component переопределения
/// не нужны и вредны: любой `scrollbar-width`/`scrollbar-color` вне `@supports not selector(...)`
/// отключает `::-webkit-scrollbar` в Chromium 121+ вместе с отступами дорожки.
fn scrollbar_rules() -> [String; 2] {
    let inset = SCROLLBAR_INSET_PX;
    [
        // Firefox: стандартные свойства (отступы дорожки там недоступны).
        "@supports not selector(::-webkit-scrollbar){*{scrollbar-width:thin;scrollbar-color:#e8c77b #ffffff1a}}"
            .to_owned(),
        // Chromium/Safari: узкая дорожка с отступами по длине скроллбара.
        format!(
            "@supports selector(::-webkit-scrollbar){{\
             *::-webkit-scrollbar{{width:6px;height:6px}}\
             *::-webkit-scrollbar-button{{display:none;width:0;height:0}}\
             *::-webkit-scrollbar-corner{{background:transparent}}\
             *::-webkit-scrollbar-track{{background:#ffffff1a;border-radius:6px}}\
             *::-webkit-scrollbar-track:vertical{{margin-top:{inset}px;margin-bottom:{inset}px}}\
             *::-webkit-scrollbar-track:horizontal{{margin-left:{inset}px;margin-right:{inset}px}}\
             *::-webkit-scrollbar-thumb{{background:linear-gradient(120deg,#f0d58d,#b88a3d);border-radius:6px;min-height:32px;min-width:32px}}\
             *::-webkit-scrollbar-thumb:hover{{background:#f0d58d}}}}"
        ),
    ]
}

pub(crate) fn install() {
    super::tokens::install();
    global("*", "box-sizing:border-box");
    for rule in scrollbar_rules() {
        at_rule(&rule);
    }
    global(
        "body",
        "margin:0;min-height:100vh;color:var(--cream);font-family:'DM Sans',sans-serif;\
         background:radial-gradient(ellipse at 50% 35%,#174b3b 0,var(--bg) 48%,#061713 100%);overflow-x:hidden",
    );
    global(
        "body::before",
        "content:\"\";position:fixed;inset:0;pointer-events:none;opacity:.45;\
         background-image:radial-gradient(2px 2px at 20% 30%,#fff 50%,transparent 60%),\
         radial-gradient(1px 1px at 70% 20%,#fff 50%,transparent 60%),\
         radial-gradient(2px 2px at 85% 65%,#fff 50%,transparent 60%);\
         background-size:220px 220px;animation:snow 18s linear infinite",
    );
    global("button,input,textarea", "font:inherit");
    global("button", "cursor:pointer");
    global(
        "h1",
        "font:600 clamp(36px,6vw,62px)/1.05 'Playfair Display',serif;margin:13px 0",
    );
    global("h1 span", "color:var(--gold)");
    global(
        "label",
        "display:block;margin:16px 0 6px;font-size:13px;color:#e6d8b7",
    );
    global(
        "input,textarea",
        "display:block;width:100%;margin-top:8px;padding:12px 13px;border:1px solid var(--line);\
         border-radius:10px;background:#061d18;color:var(--cream);resize:vertical",
    );
    global(
        "input:focus,textarea:focus",
        "outline:1px solid var(--gold)",
    );
    global("a", "color:var(--gold)");
    global("footer", "margin-top:26px;color:#8da99a;font-size:12px");
    global(
        "button:focus-visible,a:focus-visible,input:focus-visible,textarea:focus-visible",
        "outline:2px solid var(--gold);outline-offset:3px",
    );
    // Also cover native selects, summaries, contenteditable and custom tabindex targets.
    global(
        ":focus-visible",
        "outline:2px solid var(--gold);outline-offset:3px",
    );

    at_rule("@keyframes snow{to{background-position:0 220px}}");
    at_rule("@keyframes button-spinner-rotate{to{transform:rotate(360deg)}}");
    at_rule("@keyframes like-heart-trail{0%{opacity:0;transform:translate(-50%,-50%) scale(.25)}12%{opacity:.82}100%{opacity:0;transform:translate(calc(-50% + var(--trail-x)),calc(-50% + var(--trail-y))) scale(var(--trail-scale))}}");
    at_rule("@keyframes ornament-gold-glow{0%,100%{box-shadow:0 0 12px #f5d98f66,inset -6px -7px 9px #0005,inset 4px 4px 7px #ffffff66}50%{box-shadow:0 0 27px #f5d98fcc,inset -6px -7px 9px #0005,inset 4px 4px 7px #ffffff66}}");
    at_rule("@keyframes ornament-halo-flicker{0%,100%{opacity:.35;transform:scale(.92)}30%{opacity:.9;transform:scale(1.08)}45%{opacity:.55;transform:scale(.98)}65%{opacity:1;transform:scale(1.14)}}");
    at_rule("@keyframes like-pending-pulse{from{opacity:.42;transform:scale(.88)}to{opacity:1;transform:scale(1.12)}}");
    at_rule("@keyframes presentation-glow{to{box-shadow:0 0 18px #ffe7a0,0 0 30px #f2c96d}}");
    at_rule("@keyframes story-progress{from{width:0}to{width:100%}}");
    at_rule("@keyframes finale-arrive{from{opacity:0;transform:translateY(14px) scale(.985)}to{opacity:1;transform:translateY(0) scale(1)}}");
    at_rule("@keyframes confetti-fall{0%{translate:0 -5vh;rotate:0deg;opacity:0}10%{opacity:.9}100%{translate:24px 100vh;rotate:540deg;opacity:0}}");
    at_rule(
        "@media(prefers-reduced-motion:reduce){body::before{animation:none}\
         *,*::before,*::after{scroll-behavior:auto!important;transition:none!important}}",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_scrollbar_properties_never_apply_where_webkit_styling_is_supported() {
        let [firefox, webkit] = scrollbar_rules();
        assert!(firefox.starts_with("@supports not selector(::-webkit-scrollbar)"));
        assert!(firefox.contains("scrollbar-width:thin"));
        assert!(!webkit.contains("scrollbar-width"));
        assert!(!webkit.contains("scrollbar-color"));
    }

    #[test]
    fn webkit_track_is_inset_on_both_axes_beyond_the_largest_container_radius() {
        let [_, webkit] = scrollbar_rules();
        assert!(webkit.contains("track:vertical{margin-top:24px;margin-bottom:24px}"));
        assert!(webkit.contains("track:horizontal{margin-left:24px;margin-right:24px}"));
    }
}
