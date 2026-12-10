//! Именованные стили компонентов (бывшие классы `style.css`).

use super::engine::{sx, sxe, Ext};

/// Базовая «пилюля» (плашка и вторичная кнопка).
pub(crate) const PILL: &str = "border-radius:30px;padding:11px 19px;border:1px solid #d8b96d66;color:#f8e9c4;background:#0b2c24d9";
const PRIMARY: &str = "border:0;background:linear-gradient(120deg,#f0d58d,var(--gold-2));color:var(--ink);font-weight:700";

const PANEL: &str = "width:min(100%,480px);margin:34px auto;padding:34px 30px;border:1px solid #d8b96d66;border-radius:20px;background:linear-gradient(145deg,#174336,#0a251f);box-shadow:0 25px 90px #0006;text-align:left";
const DIALOG_P: &str = "color:#e5e6d8;line-height:1.65;white-space:pre-wrap";
const MODAL: &str = "position:fixed;inset:0;display:flex;align-items:center;justify-content:center;border:0;margin:0;max-width:none;max-height:none;width:100%;height:100%;background:transparent;color:inherit";

pub(crate) fn pill() -> String {
    sx(PILL)
}
pub(crate) fn secondary() -> String {
    sx(PILL)
}
pub(crate) fn primary() -> String {
    sx(&format!("{PILL};{PRIMARY}"))
}
/// Основная кнопка на всю ширину (панели, формы).
pub(crate) fn primary_block(margin_top: u32) -> String {
    sx(&format!(
        "{PILL};{PRIMARY};width:100%;margin-top:{margin_top}px"
    ))
}

pub(crate) fn shell(authenticated: bool) -> String {
    let base = "width:min(1120px,100%);margin:auto;padding:36px 22px 28px;position:relative;text-align:center";
    if authenticated {
        sxe(
            &format!("{base};padding-top:92px"),
            &[Ext::Media(
                "(max-width:600px)",
                "padding:28px 12px;padding-top:72px",
            )],
        )
    } else {
        sxe(
            base,
            &[Ext::Media("(max-width:600px)", "padding:28px 12px")],
        )
    }
}

pub(crate) fn kicker() -> String {
    sx("font-size:10px;letter-spacing:3px;color:var(--gold);font-weight:700")
}

pub(crate) fn eyebrow() -> String {
    sx("font-size:10px;letter-spacing:3px;color:var(--gold);font-weight:700")
}

pub(crate) fn kicker_center() -> String {
    sx("font-size:10px;letter-spacing:3px;color:var(--gold);font-weight:700;text-align:center")
}

pub(crate) fn lead() -> String {
    sxe(
        "color:#c3d5c9;margin:0 0 20px;max-width:650px;font-size:15px",
        &[Ext::Media("(max-width:600px)", "font-size:14px")],
    )
}

pub(crate) fn team_subtitle() -> String {
    sx("margin:-5px 0 18px;color:var(--gold);font-size:clamp(16px,2vw,20px);font-weight:400;letter-spacing:.02em")
}

pub(crate) fn toolbar() -> String {
    sxe(
        "display:flex;justify-content:center;gap:10px;flex-wrap:wrap;margin:16px 0",
        &[Ext::Media(
            "(min-width:900px)",
            "justify-content:flex-start",
        )],
    )
}

pub(crate) fn online_count() -> String {
    // flex + align-items:center: в строке тулбара пилюля растягивается по высоте соседей,
    // и без центрирования текст прижимался бы к верхней кромке.
    sx(&format!("{PILL};display:flex;align-items:center;justify-content:center;padding:8px 13px;font-size:12px;font-variant-numeric:tabular-nums;white-space:nowrap"))
}

pub(crate) fn button_spinner_wrap() -> String {
    sx("position:absolute;inset:0;display:grid;place-items:center;pointer-events:none")
}
pub(crate) fn button_spinner() -> String {
    sx("display:block;width:18px;height:18px;animation:button-spinner-rotate .8s linear infinite")
}

pub(crate) fn note() -> String {
    sx("font-size:13px;color:#ffd0a0;min-height:18px;margin-top:var(--sf-note-gap,12px);white-space:pre-wrap")
}

pub(crate) fn muted() -> String {
    sx("font-size:13px;color:#b8c9bd;text-align:center;line-height:1.55")
}

pub(crate) fn muted_in_dialog() -> String {
    sx("font-size:13px;color:#e5e6d8;text-align:center;line-height:1.65;white-space:pre-wrap;margin:var(--sf-text-gap,13px) 0")
}

/// Рамка сцены заполняет свою ячейку (колонку на десктопе, верх экрана на мобильном).
pub(crate) fn tree_frame() -> String {
    sx("position:relative;container-type:size;width:100%;height:100%;overflow:hidden;background:#10251e")
}

/// «Мир» сцены: картинка с её пропорциями, покрывающая контейнер без JS
/// (аналог `object-fit: cover`). Шары и камера (B6) позиционируются в процентах картинки.
pub(crate) fn scene_world() -> String {
    let aspect = crate::views::ornaments::IMAGE_ASPECT;
    sx(&format!(
        "position:absolute;left:50%;top:50%;width:max(100cqw,calc(100cqh*{aspect}));aspect-ratio:2752/1536;transform:translate(-50%,-50%)"
    ))
}

pub(crate) fn tree_art() -> String {
    sx("position:absolute;inset:0;width:100%;height:100%;object-fit:cover")
}

pub(crate) fn hotspots() -> String {
    sx("position:absolute;inset:0")
}

pub(crate) fn ornament(dense: bool) -> String {
    let base = "position:absolute;transform:translate(-50%,-50%);border-radius:50%;border:1px solid #fff9;box-shadow:inset -6px -7px 9px #0007,inset 4px 4px 7px #ffffff66,0 3px 8px #0009;transition:transform .18s,filter .18s;display:grid;place-items:center;color:#fff8e5;font-weight:700;padding:0";
    // Размер от высоты сцены (cqh): clamp(5% высоты, 22px, 40px); для плотных раскладок меньше.
    let size = if dense {
        "width:clamp(16px,3.5cqh,28px);height:clamp(16px,3.5cqh,28px);font-size:clamp(7px,1.3cqh,10px)"
    } else {
        "width:clamp(22px,5cqh,40px);height:clamp(22px,5cqh,40px);font-size:clamp(8px,1.8cqh,12px)"
    };
    sxe(
        &format!("{base};{size}"),
        &[
            Ext::Pseudo(":hover", "transform:translate(-50%,-50%) scale(1.2);filter:brightness(1.2);z-index:3"),
            // Область нажатия не меньше 24×24px (WCAG 2.2, 2.5.8) независимо от размера шара.
            Ext::Pseudo("::after", "content:\"\";position:absolute;left:50%;top:50%;width:max(100%,24px);height:max(100%,24px);transform:translate(-50%,-50%);border-radius:50%"),
        ],
    )
}
/// Цвет шара: свободный / с поздравлением.
pub(crate) fn ornament_bg(filled: bool) -> &'static str {
    if filled {
        "radial-gradient(circle at 30% 25%,#fff2c2,#e8bd65 48%,#a87328)"
    } else {
        "linear-gradient(145deg,#102b22ee,#07130fee)"
    }
}
/// Пульсация шара, который сейчас показывает презентация.
pub(crate) fn ornament_presenting() -> String {
    sxe(
        "animation:presentation-glow 1.6s ease-in-out infinite alternate",
        &[Ext::Media(
            "(prefers-reduced-motion:reduce)",
            "animation:none",
        )],
    )
}

pub(crate) fn overlay() -> String {
    sxe(
        &format!("{MODAL};z-index:10;padding:18px"),
        &[
            Ext::Pseudo(":not([open])", "display:none"),
            Ext::Pseudo(
                "::backdrop",
                "background:#020b09c9;backdrop-filter:blur(8px)",
            ),
        ],
    )
}
pub(crate) fn dialog_box() -> String {
    // Колонка: текст поздравления забирает/отдаёт высоту сам (см. `greeting_content`), поэтому
    // внешний скролл окна появляется только когда не помещается даже минимальная высота текста.
    sxe("position:relative;display:flex;flex-direction:column;width:min(100%,480px);max-height:min(88vh,760px);overflow-y:auto;padding:38px 32px 30px;border:1px solid #d8b96d66;border-radius:20px;background:linear-gradient(145deg,#174336,#0a251f);box-shadow:0 25px 90px #0009;text-align:center", &[Ext::Media("(max-width:480px)", "padding:38px 18px 22px")])
}
pub(crate) fn dialog_title() -> String {
    sx("font:600 28px 'Playfair Display',serif;font-size:var(--sf-title,28px);margin:var(--sf-title-gap,12px) 0")
}
/// Обёртка аватара, заголовка и текста: может сжиматься, чтобы скроллился только текст.
pub(crate) fn greeting_content() -> String {
    sx("display:flex;flex-direction:column;flex:1 1 auto;min-height:0")
}

/// Текст поздравления: единственный скролл диалога; скроллбар глобальный (см. `global.rs`).
pub(crate) fn greeting_message() -> String {
    sx(&format!("{DIALOG_P};flex:1 1 auto;min-height:6em;overflow-y:auto;overflow-wrap:anywhere;text-align:left;padding:0 8px 0 4px"))
}

pub(crate) fn close() -> String {
    sx("position:absolute;right:15px;top:10px;border:0;background:none;color:#d9d0b9;font-size:28px")
}

pub(crate) fn greeting_navigation() -> String {
    sxe(
        "display:flex;align-items:center;justify-content:space-between;gap:10px;margin:22px 0 16px",
        &[Ext::Media("(max-width:480px)", "gap:6px")],
    )
}

pub(crate) fn nav_secondary_dialog() -> String {
    sxe(
        &format!("{PILL};padding:9px 13px;white-space:nowrap"),
        &[
            Ext::Pseudo(":disabled", "opacity:.38;cursor:not-allowed"),
            Ext::Media("(max-width:480px)", "padding:9px 10px;font-size:12px"),
        ],
    )
}

pub(crate) fn greeting_counter() -> String {
    sxe(
        "font-size:12px;color:#c3d5c9;white-space:nowrap",
        &[Ext::Media("(max-width:480px)", "font-size:11px")],
    )
}

pub(crate) fn presentation_overlay() -> String {
    sxe(
        &format!("{MODAL};z-index:30;padding:20px"),
        &[
            Ext::Pseudo(":not([open])", "display:none"),
            Ext::Pseudo("::backdrop", "background:radial-gradient(ellipse at 50% 20%,#205644f5,#061a16f7 72%);backdrop-filter:blur(12px)"),
            Ext::Media("(max-width:760px)", "display:block;padding:0;overflow:hidden"),
        ],
    )
}
pub(crate) fn presentation_card() -> String {
    sxe(
        "position:relative;width:min(56vw,760px);max-height:92vh;margin-left:auto;margin-right:clamp(16px,4vw,64px);overflow-y:auto;padding:clamp(24px,5vw,52px);padding-top:clamp(24px,4vw,44px);padding-bottom:96px;border:1px solid #e8c77b88;border-radius:26px;background:linear-gradient(145deg,#174336f5,#071e19f8);box-shadow:0 28px 100px #000b;text-align:center;touch-action:pan-y",
        &[
            Ext::Media("(max-width:760px)", "position:absolute;top:46%;right:10px;bottom:calc(86px + env(safe-area-inset-bottom));left:10px;width:auto;max-width:none;max-height:none;margin:0;padding:16px 14px 18px;overflow-y:auto;overscroll-behavior:contain;border-radius:18px"),
            Ext::Media("(max-width:760px) and (max-height:640px)", "top:40%;bottom:calc(76px + env(safe-area-inset-bottom));padding:12px"),
        ],
    )
}
pub(crate) fn presentation_content(finale: bool) -> String {
    let base =
        "display:flex;flex-direction:column;justify-content:center;min-height:calc(92vh - 190px)";
    if !finale {
        return sxe(base, &[Ext::Media("(max-width:760px)", "min-height:100%")]);
    }
    sxe(&format!("{base};position:relative;isolation:isolate;padding:14px 0 20px;animation:finale-arrive .65s cubic-bezier(.2,.8,.2,1) both"), &[
        Ext::Pseudo("::before", "content:\"✦\";position:absolute;z-index:-1;color:#f6d88e;opacity:.65;pointer-events:none;text-shadow:0 0 18px #f6d88e;top:8px;left:clamp(20px,8%,64px);font-size:25px"),
        Ext::Pseudo("::after", "content:\"✦\";position:absolute;z-index:-1;color:#f6d88e;opacity:.65;pointer-events:none;text-shadow:0 0 18px #f6d88e;right:clamp(20px,8%,64px);bottom:12px;font-size:34px"),
        Ext::Media("(max-width:760px)", "min-height:100%"),
        Ext::Media("(prefers-reduced-motion:reduce)", "animation:none"),
    ])
}
pub(crate) fn presentation_author() -> String {
    sxe(
        "display:flex;justify-content:center;align-items:center;margin:0 auto 12px",
        &[Ext::Media("(max-width:760px)", "margin-bottom:8px")],
    )
}
pub(crate) fn presentation_avatar() -> String {
    sxe("display:block;width:clamp(60px,7cqw,92px);height:clamp(60px,7cqw,92px);object-fit:cover;border-radius:50%;border:2px solid #e8c77b99;box-shadow:0 8px 28px #0008", &[Ext::Media("(max-width:760px)", "width:48px;height:48px")])
}
pub(crate) fn presentation_avatar_fallback() -> String {
    sxe("display:grid;place-items:center;width:clamp(60px,7cqw,92px);height:clamp(60px,7cqw,92px);border-radius:50%;border:1px solid #e8c77b88;background:linear-gradient(145deg,#315b49,#102b22);color:var(--gold);font:600 clamp(22px,2.8cqw,34px) 'Playfair Display',serif;box-shadow:0 8px 28px #0008", &[Ext::Media("(max-width:760px)", "width:48px;height:48px;font-size:18px")])
}
pub(crate) fn presentation_quote() -> String {
    sxe(
        "font:500 clamp(22px,3.2cqw,40px)/1.3 'Playfair Display',serif;quotes:'«' '»';margin-top:14px",
        &[Ext::Media("(max-width:760px)", "font-size:clamp(18px,5vw,21px);line-height:1.45;margin-top:10px")],
    )
}

pub(crate) fn presentation_title(finale: bool) -> String {
    let base = "font:600 clamp(19px,2.4cqw,30px)/1.2 'Playfair Display',serif;color:var(--gold);margin:0 0 10px";
    if finale {
        sxe(
            "font:600 clamp(38px,6vw,62px)/1.12 'Playfair Display',serif;color:var(--gold);margin:18px 0;text-shadow:0 3px 28px #e8bd6555",
            &[Ext::Media(
                "(max-width:760px)",
                "font-size:clamp(30px,8vw,40px);margin:12px 0",
            )],
        )
    } else {
        sxe(
            base,
            &[Ext::Media(
                "(max-width:760px)",
                "font-size:18px;margin-bottom:8px",
            )],
        )
    }
}
pub(crate) fn presentation_message(finale: bool) -> String {
    let base = "max-height:38vh;overflow-y:auto;overflow-wrap:anywhere;white-space:pre-wrap;color:var(--cream);font-size:clamp(17px,2.2vw,22px);line-height:1.7;margin:22px auto";
    let width = if finale {
        "max-width:560px"
    } else {
        "max-width:620px"
    };
    sxe(
        &format!("{base};{width}"),
        &[Ext::Media(
            "(max-width:760px)",
            "max-height:18dvh;width:100%;font-size:17px;line-height:1.5;margin:12px auto",
        )],
    )
}

pub(crate) fn presentation_counter() -> String {
    sxe(
        "color:#c3d5c9;font-size:13px;font-variant-numeric:tabular-nums;margin:14px 0",
        &[Ext::Media(
            "(max-width:760px)",
            "font-size:12px;margin:8px 0",
        )],
    )
}

pub(crate) fn presentation_controls() -> String {
    sx("display:flex;align-items:center;justify-content:center;gap:8px;flex:none")
}

pub(crate) fn presentation_round_control() -> String {
    sxe(
        "display:grid;place-items:center;flex:none;width:46px;height:46px;padding:0;border:1px solid #e8c77b88;border-radius:50%;background:#000b;color:var(--cream);font-size:20px;line-height:1;box-shadow:0 4px 18px #0006",
        &[Ext::Media("(max-width:760px)", "width:40px;height:40px;font-size:17px")],
    )
}

pub(crate) fn presentation_exit_control() -> String {
    sxe(
        "position:fixed;z-index:45;top:max(18px,env(safe-area-inset-top));right:max(18px,env(safe-area-inset-right));display:grid;place-items:center;width:46px;height:46px;padding:0;border:1px solid #e8c77b88;border-radius:50%;background:#000b;color:var(--cream);font-size:28px;line-height:1;box-shadow:0 4px 18px #0006",
        &[Ext::Media("(max-width:760px)", "top:max(12px,env(safe-area-inset-top));right:max(12px,env(safe-area-inset-right));width:40px;height:40px;font-size:24px")],
    )
}

pub(crate) fn presentation_audio_controls() -> String {
    sx("display:flex;align-items:center;justify-content:center;gap:8px;flex:none")
}

pub(crate) fn presentation_footer_controls() -> String {
    sx("display:flex;align-items:center;justify-content:center;gap:10px;flex-wrap:wrap;margin-top:16px")
}

pub(crate) fn presentation_repeat_control() -> String {
    sx("display:inline-flex;align-items:center;justify-content:center;gap:8px;padding:12px 20px;border:1px solid #e8c77b99;border-radius:999px;background:#09251edb;color:var(--cream);font-weight:700")
}

pub(crate) fn audio_dock() -> String {
    sxe("display:flex;align-items:center;justify-content:center;gap:10px;position:fixed;z-index:40;left:50%;bottom:max(14px,env(safe-area-inset-bottom));transform:translateX(-50%);flex-wrap:nowrap;width:max-content;max-width:calc(100vw - 24px);padding:10px 14px;border:1px solid #e8c77b88;border-radius:999px;background:#071e19ed;box-shadow:0 8px 32px #000b;backdrop-filter:blur(12px)", &[Ext::Media("(max-width:760px)", "bottom:max(8px,env(safe-area-inset-bottom));gap:6px;padding:7px 8px;max-width:calc(100vw - 16px)")])
}

pub(crate) fn icon_control() -> String {
    sxe(&format!("{PILL};padding:0;width:42px;height:42px;flex:none;display:inline-flex;align-items:center;justify-content:center;font-size:18px;line-height:1"), &[Ext::Media("(max-width:760px)", "width:36px;height:36px;font-size:15px")])
}

pub(crate) fn volume_control() -> String {
    sxe(
        "display:flex;align-items:center;gap:9px;margin:0 4px;color:#e6d8b7;font-size:12px",
        &[Ext::Media(
            "(max-width:760px)",
            "justify-content:center;gap:5px;margin:0 2px",
        )],
    )
}

pub(crate) fn volume_icon() -> String {
    sx("font-size:16px;line-height:1")
}

pub(crate) fn volume_input() -> String {
    sxe(
        "margin:0;padding:0;accent-color:var(--gold);width:88px",
        &[Ext::Media("(max-width:760px)", "width:60px")],
    )
}

/// Невидимые зоны тапа (только на мобильных).
pub(crate) fn tap_zone(prev: bool) -> String {
    let side = if prev { "left:0" } else { "right:0" };
    sxe("display:none", &[Ext::Media("(max-width:760px)", &format!("display:block;position:absolute;z-index:3;top:34%;bottom:30%;width:12%;padding:0;border:0;border-radius:0;background:transparent;opacity:0;touch-action:pan-y;{side}"))])
}

pub(crate) fn presentation_progress() -> String {
    sxe(
        "display:flex;gap:5px;width:100%;margin:0 0 24px",
        &[Ext::Media(
            "(max-width:760px)",
            "position:fixed;z-index:46;top:max(12px,env(safe-area-inset-top));left:12px;right:64px;width:auto;gap:3px;margin:0",
        )],
    )
}

pub(crate) fn progress_segment() -> String {
    sxe(
        "height:4px;flex:1;min-width:0;overflow:hidden;border-radius:99px;background:#ffffff38",
        &[Ext::Media("(max-width:760px)", "height:3px")],
    )
}

pub(crate) fn progress_fill() -> String {
    sx("display:block;height:100%;width:0;background:#f8e9c4;border-radius:99px")
}

/// Бегущий сегмент; длительность задаётся единственной константой `SLIDE_MS`.
pub(crate) fn progress_fill_running() -> String {
    sxe(
        "animation:story-progress var(--slide-ms,4000ms) linear forwards",
        &[Ext::Media(
            "(prefers-reduced-motion:reduce)",
            "animation:none;width:100%!important",
        )],
    )
}
/// Reserved for the phase-specific voting/presentation templates.
#[allow(dead_code)]
pub(crate) fn presentation_like(liked: bool) -> String {
    let base = "display:inline-flex;align-items:center;justify-content:center;gap:8px;margin:12px auto 0;min-width:76px;padding:10px 18px;border:1px solid #e8c77b88;border-radius:999px;background:#09251edb;color:var(--cream);font-size:18px;font-weight:700;box-shadow:0 5px 18px #0004";
    let media = [Ext::Media("(max-width:760px)", "margin-top:8px")];
    if liked {
        sxe(
            &format!("{base};color:#ff7885;border-color:#ff7885;background:#4b1723"),
            &media,
        )
    } else {
        sxe(base, &media)
    }
}

/// Reserved for the phase-specific voting/presentation templates.
#[allow(dead_code)]
pub(crate) fn presentation_like_heart() -> String {
    sx("font-size:36px;line-height:1")
}

pub(crate) fn leaderboard() -> String {
    sxe(
        "width:min(100%,500px);margin:24px auto 4px;text-align:left",
        &[Ext::Media("(max-width:760px)", "margin:12px auto 4px")],
    )
}

pub(crate) fn leaderboard_title() -> String {
    sxe("margin:0 0 14px;text-align:center;color:var(--gold);font:600 21px 'Playfair Display',serif", &[Ext::Media("(max-width:760px)", "font-size:17px;margin-bottom:8px")])
}

pub(crate) fn leaderboard_name() -> String {
    sx("flex:1;color:var(--cream);font-size:14px")
}

pub(crate) fn leaderboard_likes() -> String {
    sx("color:#ff8790;font-size:13px;font-weight:700;white-space:nowrap")
}

pub(crate) fn avatar(initials: bool) -> String {
    avatar_with_margin(initials, "12px auto")
}

/// Аватар в строке (flex-карточка, ячейка таблицы): `auto` по горизонтали во flex-контейнере
/// центрировал бы его и отодвигал текст, поэтому прижимаем к левому краю, сохраняя прежние
/// вертикальные отступы.
pub(crate) fn row_avatar(initials: bool) -> String {
    avatar_with_margin(initials, "12px 0")
}

fn avatar_with_margin(initials: bool, margin: &str) -> String {
    let base = format!("display:block;width:76px;height:76px;flex:none;margin:{margin};border-radius:50%;object-fit:cover;border:2px solid var(--gold);box-shadow:0 4px 18px #0006");
    if initials {
        sx(&format!("{base};display:grid;place-items:center;background:linear-gradient(145deg,#477c65,#173c31);color:var(--cream);font-weight:600;font-size:22px;letter-spacing:.04em"))
    } else {
        sx(&base)
    }
}
pub(crate) fn ipsen_brand() -> String {
    sxe(
        "position:relative;display:block;flex:none;width:168px;height:48px",
        &[Ext::Media("(max-width:600px)", "width:126px;height:36px")],
    )
}

pub(crate) fn participant_brand_slot() -> String {
    // Отрицательные поля гасят боковой padding контейнера прокрутки.
    sxe(
        "display:flex;flex:none;align-self:stretch;align-items:center;justify-content:flex-end;min-height:62px;margin:0 -28px;padding:7px 22px 7px 12px",
        &[Ext::Media("(max-width:899px)", "margin:0 -16px")],
    )
}

pub(crate) fn participant_sidebar_scroll() -> String {
    sxe(
        "flex:1;min-height:0;overflow-y:auto;overscroll-behavior:contain;padding:0 28px 28px;display:flex;flex-direction:column;align-items:stretch;text-align:left",
        &[Ext::Media("(max-width:899px)", "align-items:center;text-align:center;padding:0 16px 24px")],
    )
}

pub(crate) fn ipsen_brand_img() -> String {
    sx("display:block;width:100%;height:100%;object-fit:contain")
}

pub(crate) fn panel() -> String {
    sxe(
        PANEL,
        &[Ext::Media("(max-width:600px)", "padding:28px 20px")],
    )
}
pub(crate) fn adm_create_title() -> String {
    sx("font:600 27px 'Playfair Display',serif;text-align:center;margin:12px 0")
}

pub(crate) fn adm_item() -> String {
    sx("border:1px solid var(--line);border-radius:var(--r);padding:12px;background:var(--bg-deep)")
}

pub(crate) fn adm_item_name() -> String {
    sx("color:var(--gold)")
}

pub(crate) fn adm_item_note() -> String {
    sx("display:block;color:var(--muted);margin:5px 0 10px")
}

pub(crate) fn adm_item_button() -> String {
    sx(&format!(
        "{PILL};font-size:12px;padding:7px 10px;margin:2px"
    ))
}

pub(crate) fn adm_invite_list() -> String {
    sx("width:100%;margin:0 0 24px;padding:22px;border:1px solid var(--line);border-radius:var(--r);background:var(--bg);text-align:left")
}

pub(crate) fn adm_list_title() -> String {
    sx("font:600 24px 'Playfair Display',serif;text-align:center;color:var(--gold)")
}

pub(crate) fn adm_list_label() -> String {
    sx("display:block;margin:12px 0;font-size:13px;color:var(--cream)")
}

pub(crate) fn adm_list_input() -> String {
    sx("font-size:12px;color:var(--gold)")
}

pub(crate) fn adm_invite() -> String {
    sx("max-width:620px;margin:22px auto;padding:16px 18px;border:1px solid var(--line);border-radius:var(--r);background:var(--bg);text-align:left")
}

pub(crate) fn adm_invite_text() -> String {
    sx("margin:0 0 10px;color:var(--muted);font-size:13px;line-height:1.5")
}

pub(crate) fn adm_invite_input() -> String {
    sxe(
        "margin:0;cursor:text;font-size:13px;color:var(--gold)",
        &[Ext::Pseudo(
            ":focus",
            "outline:2px solid var(--gold);outline-offset:2px",
        )],
    )
}

/// Корень экрана участника: на десктопе две колонки (сцена + боковая панель 400px),
/// на мобильном сцена сверху и шторка снизу. Высота сцены на мобильном — `--stage-h`.
pub(crate) fn participant_shell() -> String {
    sx("position:relative;min-height:100vh;text-align:center")
}

pub(crate) fn participant_layout() -> String {
    sxe(
        "display:flex;flex-direction:column;height:100vh;height:100dvh",
        &[Ext::Media(
            "(min-width:900px)",
            "display:grid;grid-template-columns:minmax(0,1fr) 400px",
        )],
    )
}

pub(crate) fn participant_stage() -> String {
    sxe(
        "flex:none;height:var(--stage-h,46dvh);min-height:0;transition:height .35s ease",
        &[
            Ext::Media("(min-width:900px)", "height:100%"),
            Ext::Media("(prefers-reduced-motion:reduce)", "transition:none"),
        ],
    )
}

/// Боковая панель на десктопе, шторка на мобильном.
pub(crate) fn participant_sidebar() -> String {
    sxe(
        "position:relative;z-index:2;flex:1;min-height:0;overflow:hidden;display:flex;flex-direction:column;margin-top:-16px;padding:0;border-radius:22px 22px 0 0;border-top:1px solid var(--line);box-shadow:0 -12px 30px #0008;background:linear-gradient(180deg,var(--bg),var(--bg-deep))",
        &[Ext::Media(
            "(min-width:900px)",
            "flex:none;margin-top:0;height:100%;border-radius:0;border-top:0;border-left:1px solid var(--line);box-shadow:none",
        )],
    )
}

/// Ручка шторки (только на мобильном).
pub(crate) fn sheet_handle() -> String {
    sxe(
        "position:sticky;top:0;z-index:1;flex:none;display:grid;place-items:center;width:100%;height:30px;margin:0 0 4px;padding:0;border:0;background:transparent",
        &[Ext::Media("(min-width:900px)", "display:none")],
    )
}

pub(crate) fn sheet_handle_bar() -> String {
    sx("display:block;width:44px;height:5px;border-radius:99px;background:var(--gold)")
}

/// Заголовок боковой панели (компактнее глобального `h1`).
pub(crate) fn hero_title() -> String {
    sx("font:600 clamp(32px,4.4vw,44px)/1.05 'Playfair Display',serif;margin:13px 0")
}

/// Правый верхний угол сцены: кольцо прогресса и кнопка Play (до B5).
pub(crate) fn scene_overlay_prog() -> String {
    sxe(
        "position:absolute;z-index:4;right:20px;top:20px;display:flex;flex-direction:column;align-items:flex-end;gap:8px;pointer-events:none",
        &[Ext::Media("(max-width:600px)", "right:12px;top:56px")],
    )
}

/// Плашка с кольцом: «15 из 20 игрушек заполнено».
pub(crate) fn ring_chip() -> String {
    sxe(
        "display:flex;align-items:center;gap:10px;background:#04100dcc;backdrop-filter:blur(6px);border:1px solid var(--line);border-radius:40px;padding:6px 16px 6px 6px;font-size:13px;color:var(--muted);text-align:left",
        &[Ext::Media("(max-width:600px)", "padding:4px 14px 4px 4px")],
    )
}

pub(crate) fn ring_text_main() -> String {
    sx("display:block;color:var(--cream);font-size:15px;font-weight:700;font-variant-numeric:tabular-nums")
}

pub(crate) fn ring_text_sub() -> String {
    sxe(
        "display:block;font-size:12px",
        &[Ext::Media("(max-width:600px)", "display:none")],
    )
}

/// Приветствие в левом верхнем углу сцены.
pub(crate) fn hello() -> String {
    sxe(
        "position:absolute;z-index:3;left:22px;top:20px;margin:0;font:600 clamp(26px,3.6cqw,42px)/1.05 'Playfair Display',serif;text-shadow:0 2px 12px #000a;pointer-events:none;text-align:left",
        &[Ext::Media("(max-width:600px)", "left:14px;top:14px;font-size:24px")],
    )
}

pub(crate) fn hello_name() -> String {
    sx("color:var(--gold);font-style:italic")
}

/// Фоновая сцена полноэкранной презентации.
pub(crate) fn presentation_scene() -> String {
    sxe(
        "position:absolute;inset:0;overflow:hidden;pointer-events:none;opacity:.78;mask-image:linear-gradient(to bottom,#000 65%,transparent 100%)",
        &[Ext::Media("(max-width:760px)", "height:60%;opacity:.9;mask-image:linear-gradient(to bottom,#000 70%,transparent 100%)")],
    )
}
pub(crate) fn presentation_scene_world() -> String {
    let aspect = crate::views::ornaments::IMAGE_ASPECT;
    sx(&format!("position:absolute;left:50%;top:50%;width:max(100vw,calc(100vh*{aspect}));aspect-ratio:2752/1536;transform:translate(-50%,-50%);transform-origin:50% 50%;transition:transform .9s cubic-bezier(.2,.8,.2,1)"))
}

pub(crate) fn leaderboard_podium() -> String {
    sxe(
        "display:flex;align-items:flex-end;justify-content:center;gap:10px;width:100%;margin:20px auto 0",
        &[Ext::Media("(max-width:760px)", "gap:6px;margin:10px auto 0")],
    )
}
pub(crate) fn leaderboard_podium_item() -> String {
    sxe(
        "display:flex;flex:1;min-width:0;max-width:150px;flex-direction:column;align-items:center;justify-content:flex-end;gap:7px;text-align:center",
        &[Ext::Media("(max-width:760px)", "gap:4px")],
    )
}
pub(crate) fn leaderboard_podium_step(rank: usize) -> String {
    let background = match rank {
        1 => "linear-gradient(180deg,#f5d98f,#b88a36)",
        2 => "linear-gradient(180deg,#d7e0dc,#71877e)",
        _ => "linear-gradient(180deg,#d9a17a,#925b43)",
    };
    sxe(
        &format!("display:grid;place-items:center;width:100%;border-radius:12px 12px 4px 4px;background:{background};color:#17231c;font-size:28px;font-weight:800;box-shadow:0 8px 24px #0004"),
        &[Ext::Media(
            "(max-width:760px)",
            "height:clamp(56px,10vh,92px)!important;font-size:20px",
        )],
    )
}
pub(crate) fn presentation_confetti() -> String {
    sxe(
        "position:absolute;inset:0;overflow:hidden;pointer-events:none;z-index:-1",
        &[Ext::Media(
            "(prefers-reduced-motion:reduce)",
            "display:none",
        )],
    )
}
pub(crate) fn presentation_confetti_piece() -> String {
    sxe("position:absolute;top:-16px;width:8px;height:14px;border-radius:2px;opacity:.85;animation:confetti-fall 3.2s linear infinite", &[Ext::Media("(prefers-reduced-motion:reduce)", "animation:none;display:none")])
}

pub(crate) fn guest_scene() -> String {
    sxe("position:relative;container-type:size;width:min(100%,1000px);height:clamp(300px,58vh,640px);margin:8px auto 18px;overflow:hidden;border:1px solid var(--line);border-radius:26px;background:#10251e;box-shadow:0 22px 75px #0007", &[Ext::Media("(max-width:600px)", "height:42vh;min-height:240px;margin:8px auto 14px;border-radius:14px")])
}
pub(crate) fn guest_scene_world() -> String {
    let aspect = crate::views::ornaments::IMAGE_ASPECT;
    sx(&format!("position:absolute;left:50%;top:50%;width:max(100cqw,calc(100cqh*{aspect}));aspect-ratio:2752/1536;transform:translate(-50%,-50%)"))
}
pub(crate) fn guest_scene_art() -> String {
    sx("display:block;position:absolute;inset:0;width:100%;height:100%;object-fit:cover;filter:brightness(.55) saturate(.75)")
}
pub(crate) fn guest_hotspots() -> String {
    sx("position:absolute;inset:0")
}
pub(crate) fn guest_ornament(mine: bool) -> String {
    let base = "position:absolute;display:grid;place-items:center;transform:translate(-50%,-50%);border-radius:50%;color:#f4f0e5;font-size:10px;font-weight:700;box-shadow:inset -5px -6px 8px #0008,inset 3px 3px 6px #ffffff55,0 3px 8px #0008";
    if mine {
        sx(&format!("{base};width:clamp(28px,5.5cqh,44px);height:clamp(28px,5.5cqh,44px);border:2px solid #f0d58d;background:radial-gradient(circle at 32% 28%,#f4f1df,#9a9b8c 58%,#555b55);box-shadow:0 0 0 4px #e8c77b44,0 0 20px 6px #e8c77b88"))
    } else {
        sx(&format!("{base};width:clamp(22px,4.5cqh,36px);height:clamp(22px,4.5cqh,36px);border:1px solid #d4d2c7aa;background:radial-gradient(circle at 32% 28%,#c8c9c0,#777d78 58%,#3c4541);opacity:.82"))
    }
}
pub(crate) fn guest_lock() -> String {
    sx("position:absolute;left:50%;top:50%;transform:translate(-50%,-50%);display:grid;place-items:center;width:58px;height:58px;border:1px solid #e8c77b66;border-radius:50%;background:#071e19a8;box-shadow:0 8px 32px #0009;font-size:26px;opacity:.85")
}

/// Токенизированная оболочка формы участника.
pub(crate) fn submission_dialog_box() -> String {
    sxe("position:relative;display:flex;flex-direction:column;width:min(100%,520px);max-height:min(calc(100dvh - 36px),800px);overflow:hidden;padding:30px 32px 24px;border:1px solid var(--line);border-radius:var(--r);background:linear-gradient(145deg,var(--bg),var(--bg-deep));box-shadow:0 25px 90px #0009;text-align:left", &[
        Ext::Media("(max-width:480px)", "padding:30px 18px 18px"),
        Ext::Media("(max-height:760px)", "padding-top:16px;padding-bottom:14px;--sf-gap:6px;--sf-label-end:0px;--sf-input-gap:4px;--sf-input-pad:7px;--sf-title:22px;--sf-title-gap:4px;--sf-text-gap:0px;--sf-note-gap:4px;--sf-submit-gap:8px;--sf-submit-pad:9px;--sf-kicker:none"),
    ])
}
pub(crate) fn form_field_label() -> String {
    sx("display:block;margin:var(--sf-gap,16px) 0 var(--sf-label-end,6px);font-size:13px;color:var(--muted)")
}
pub(crate) fn form_field_input() -> String {
    sx("display:block;width:100%;margin-top:var(--sf-input-gap,8px);padding:var(--sf-input-pad,12px) 13px;border:1px solid var(--line);border-radius:10px;background:var(--bg-deep);color:var(--cream);resize:vertical")
}
/// Message label is the only part of the form that gives up height.
pub(crate) fn form_message_label() -> String {
    sx("display:flex;flex-direction:column;flex:1 1 auto;min-height:76px;margin:var(--sf-gap,16px) 0 var(--sf-label-end,6px);font-size:13px;color:var(--muted)")
}
/// Message field owns the only vertical scrollbar in the submission dialog.
pub(crate) fn form_message_input() -> String {
    sx("display:block;flex:1 1 auto;width:100%;min-height:44px;max-height:160px;margin-top:var(--sf-input-gap,8px);padding:var(--sf-input-pad,12px) 13px;overflow-y:auto;overflow-wrap:anywhere;resize:none;border:1px solid var(--line);border-radius:10px;background:var(--bg-deep);color:var(--cream)")
}
pub(crate) fn form_file_input() -> String {
    sx("display:block;width:100%;margin-top:var(--sf-input-gap,8px);padding:var(--sf-input-pad,10px);border:1px dashed var(--line);border-radius:10px;background:var(--bg-deep);color:var(--muted)")
}
pub(crate) fn submission_submit() -> String {
    sx("display:block;flex-shrink:0;width:100%;margin-top:var(--sf-submit-gap,12px);padding:var(--sf-submit-pad,13px) 18px;border:1px solid var(--line);border-radius:999px;background:linear-gradient(120deg,var(--gold),var(--gold-2));color:var(--ink);font-weight:700")
}

pub(crate) fn adm_header() -> String {
    sxe("display:flex;align-items:center;justify-content:space-between;gap:18px;width:100%;margin:0 0 28px;padding:0 0 16px;border-bottom:1px solid var(--line);text-align:left", &[Ext::Media("(max-width:600px)", "align-items:flex-start;flex-direction:column;gap:12px;margin-bottom:20px")])
}
pub(crate) fn adm_header_brand() -> String {
    sx("display:flex;align-items:baseline;gap:12px;flex-wrap:wrap")
}
pub(crate) fn adm_header_actions() -> String {
    sx("display:flex;align-items:center;justify-content:flex-end;gap:10px;flex-wrap:wrap")
}
pub(crate) fn adm_header_user() -> String {
    sx("color:var(--muted);font-size:13px")
}
pub(crate) fn adm_header_button() -> String {
    sx("min-height:40px;padding:8px 14px;border:1px solid var(--line);border-radius:10px;background:transparent;color:var(--cream);font-size:13px")
}

pub(crate) fn adm_workspace() -> String {
    sxe("display:grid;grid-template-columns:320px minmax(0,1fr);gap:24px;width:100%;text-align:left", &[Ext::Media("(max-width:900px)", "grid-template-columns:1fr;gap:18px")])
}
pub(crate) fn adm_sidebar() -> String {
    sx("display:flex;min-width:0;flex-direction:column;align-items:stretch;gap:16px")
}
pub(crate) fn adm_main() -> String {
    sx("min-width:0;text-align:left")
}
pub(crate) fn adm_campaign_list() -> String {
    sx("width:100%;margin:0;padding:16px;border:1px solid var(--line);border-radius:var(--r);background:var(--bg);text-align:left")
}
pub(crate) fn adm_campaign_grid() -> String {
    sx("display:flex;flex-direction:column;gap:10px;margin-top:12px;text-align:left")
}
pub(crate) fn adm_mobile_sidebar_hidden() -> String {
    sxe(
        "display:block",
        &[Ext::Media("(max-width:900px)", "display:none")],
    )
}
pub(crate) fn adm_item_selected() -> String {
    sx("border-color:var(--gold);box-shadow:0 0 0 1px color-mix(in srgb,var(--gold) 35%,transparent)")
}
pub(crate) fn adm_progress_track() -> String {
    sx("width:100%;height:5px;margin:8px 0 2px;overflow:hidden;border-radius:999px;background:var(--bg-deep)")
}
pub(crate) fn adm_progress_fill() -> String {
    sx("display:block;height:100%;border-radius:inherit;background:var(--gold);transition:width .25s ease")
}
pub(crate) fn adm_system_badge() -> String {
    sx("flex:none;padding:3px 8px;border:1px solid var(--line);border-radius:999px;background:var(--bg-deep);color:var(--muted);font-size:10px;font-weight:700;white-space:nowrap")
}

pub(crate) fn adm_search_input() -> String {
    sx("width:100%;min-height:42px;margin:10px 0 4px;padding:9px 12px;border:1px solid var(--line);border-radius:10px;background:var(--bg-deep);color:var(--cream);font-size:13px")
}

pub(crate) fn adm_detail() -> String {
    sx("display:flex;flex-direction:column;gap:18px;width:100%;margin:0 0 22px")
}
pub(crate) fn adm_detail_header() -> String {
    sxe(
        "display:flex;align-items:flex-start;justify-content:space-between;gap:18px;flex-wrap:wrap",
        &[Ext::Media("(max-width:600px)", "flex-direction:column")],
    )
}
pub(crate) fn adm_detail_actions() -> String {
    sx("display:flex;align-items:center;justify-content:flex-end;gap:8px;flex-wrap:wrap")
}
pub(crate) fn adm_kpis() -> String {
    sxe(
        "display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:10px;width:100%",
        &[Ext::Media(
            "(max-width:600px)",
            "grid-template-columns:repeat(2,minmax(0,1fr));gap:8px",
        )],
    )
}
pub(crate) fn adm_kpi() -> String {
    sx("display:flex;min-width:0;flex-direction:column;gap:8px;padding:14px 16px;border:1px solid var(--line);border-radius:var(--r);background:var(--bg)")
}
pub(crate) fn adm_kpi_value() -> String {
    sx("font:600 clamp(22px,2.5vw,30px) 'Playfair Display',serif;color:var(--cream);font-variant-numeric:tabular-nums")
}

pub(crate) fn adm_status(tone: &'static str) -> String {
    let (color, background) = match tone {
        "submitted" => (
            "var(--gold)",
            "color-mix(in srgb,var(--gold) 14%,transparent)",
        ),
        "filling" => (
            "var(--gold-2)",
            "color-mix(in srgb,var(--gold-2) 16%,transparent)",
        ),
        "revoked" => (
            "var(--ruby)",
            "color-mix(in srgb,var(--ruby) 14%,transparent)",
        ),
        _ => ("var(--muted)", "var(--bg-deep)"),
    };
    sx(&format!("display:inline-flex;width:max-content;max-width:100%;padding:4px 9px;border:1px solid var(--line);border-radius:999px;background:{background};color:{color};font-size:11px;font-weight:600"))
}

pub(crate) fn choice_pill() -> String {
    sx("border:1px solid var(--line);border-radius:999px;padding:9px 15px;font:600 13px 'DM Sans',sans-serif;background:transparent;color:var(--cream)")
}
pub(crate) fn choice_pill_active() -> String {
    sx("background:var(--gold);color:#17231c")
}
pub(crate) fn adm_tab_active() -> String {
    sx("border-bottom-color:var(--gold);color:var(--cream)")
}

pub(crate) fn adm_tabs() -> String {
    sx("display:flex;align-items:center;gap:24px;overflow-x:auto;margin:18px 0 20px;border-bottom:1px solid var(--line)")
}
pub(crate) fn adm_tab() -> String {
    sx("flex:none;padding:12px 4px;margin-bottom:-1px;border:0;border-bottom:2px solid transparent;background:transparent;font-size:13px;font-weight:600;white-space:nowrap")
}
pub(crate) fn adm_invitation_tools() -> String {
    sx("display:flex;align-items:flex-end;gap:12px;flex-wrap:wrap;margin:0 0 18px;padding:16px;border:1px solid var(--line);border-radius:var(--r);background:var(--bg)")
}

pub(crate) fn adm_settings() -> String {
    sx("max-width:620px;padding:18px;border:1px solid var(--line);border-radius:var(--r);background:var(--bg)")
}

pub(crate) fn adm_settings_title() -> String {
    sx("margin:22px 0 10px;font:600 18px 'Playfair Display',serif;color:var(--cream)")
}
pub(crate) fn adm_danger_zone() -> String {
    sx("max-width:620px;margin-top:18px;padding:18px;border:1px solid color-mix(in srgb,var(--ruby) 45%,transparent);border-radius:var(--r);background:color-mix(in srgb,var(--ruby) 6%,transparent)")
}

pub(crate) fn adm_more_menu() -> String {
    sx("display:flex;flex-wrap:wrap;gap:6px;margin-top:8px;padding:8px;border:1px solid var(--line);border-radius:10px;background:var(--bg-deep)")
}

pub(crate) fn adm_new_campaign_button() -> String {
    sx("width:100%;min-height:46px;padding:11px 16px;border:1px solid var(--gold);border-radius:12px;background:var(--gold);color:var(--ink);font-weight:700;text-align:center")
}
pub(crate) fn adm_dialog_box() -> String {
    sxe("position:relative;width:min(100%,520px);max-height:min(88vh,760px);overflow-y:auto;padding:34px 28px 28px;border:1px solid var(--line);border-radius:var(--r);background:linear-gradient(145deg,var(--bg),var(--bg-deep));box-shadow:0 25px 90px #0009;text-align:left", &[Ext::Media("(max-width:480px)", "padding:34px 18px 22px")])
}

pub(crate) fn adm_danger_button() -> String {
    sx("display:block;width:100%;margin-top:16px;padding:12px 16px;border:1px solid var(--ruby);border-radius:10px;background:color-mix(in srgb,var(--ruby) 14%,transparent);color:var(--ruby);font-weight:700")
}

pub(crate) fn adm_link_row() -> String {
    sx("display:grid;grid-template-columns:auto minmax(0,1fr) auto;align-items:center;gap:10px;margin:8px 0;padding:8px 10px;border:1px solid var(--line);border-radius:10px;background:var(--bg-deep);color:var(--muted);font-size:12px")
}
pub(crate) fn adm_link_input() -> String {
    sx("margin:0;min-width:0;padding:8px 10px;font-size:12px")
}
pub(crate) fn adm_links_actions() -> String {
    sx("display:flex;flex-wrap:wrap;gap:8px;margin:14px 0 6px")
}
pub(crate) fn adm_empty_state() -> String {
    sx("display:flex;flex-direction:column;gap:7px;width:100%;padding:22px 18px;border:1px dashed var(--line);border-radius:var(--r);background:var(--bg);color:var(--cream);text-align:center")
}
pub(crate) fn adm_notice() -> String {
    sx("margin:14px 0;padding:10px 14px;border:1px solid var(--line);border-radius:10px;background:color-mix(in srgb,var(--gold) 10%,transparent);color:var(--gold);font-size:13px;line-height:1.5;white-space:pre-wrap")
}

pub(crate) fn adm_unavailable_button() -> String {
    sx("min-height:38px;padding:8px 12px;border:1px solid var(--line);border-radius:10px;background:var(--bg-deep);color:var(--muted);font-size:12px;opacity:.58;cursor:not-allowed")
}

pub(crate) fn adm_filters() -> String {
    sx("display:flex;flex-wrap:wrap;gap:8px;margin:0 0 12px")
}
pub(crate) fn adm_chip() -> String {
    sx("min-height:36px;padding:7px 14px;border:1px solid var(--line);border-radius:999px;background:transparent;color:var(--cream);font-size:13px;font-weight:600;font-variant-numeric:tabular-nums")
}
/// Выбранный фильтр: добавляется к `adm_chip` через `class_signal`.
pub(crate) fn adm_chip_active() -> String {
    sx("background:var(--gold);border-color:var(--gold);color:var(--ink)")
}
pub(crate) fn adm_table_wrap() -> String {
    sxe(
        "overflow-x:auto;border:1px solid var(--line);border-radius:var(--r);background:var(--bg)",
        &[Ext::Media(
            "(max-width:600px)",
            "overflow:visible;border:0;background:transparent",
        )],
    )
}
pub(crate) fn adm_table() -> String {
    sxe(
        "width:100%;min-width:560px;border-collapse:collapse;font-size:13px;text-align:left",
        &[Ext::Media(
            "(max-width:600px)",
            "display:block;min-width:0;border-collapse:separate;border-spacing:0",
        )],
    )
}
pub(crate) fn adm_thead() -> String {
    sxe(
        "display:table-header-group",
        &[Ext::Media("(max-width:600px)", "display:none")],
    )
}
pub(crate) fn adm_tbody() -> String {
    sxe(
        "display:table-row-group",
        &[Ext::Media("(max-width:600px)", "display:grid;gap:10px")],
    )
}
pub(crate) fn adm_mobile_row() -> String {
    sxe(
        "display:table-row",
        &[Ext::Media("(max-width:600px)", "display:grid;grid-template-columns:minmax(0,1fr) auto;gap:8px;padding:12px;border:1px solid var(--line);border-radius:12px;background:var(--bg)")],
    )
}
pub(crate) fn adm_td_participant() -> String {
    sxe(
        "",
        &[Ext::Media(
            "(max-width:600px)",
            "grid-column:1;grid-row:1;padding:0;border:0",
        )],
    )
}
pub(crate) fn adm_td_status() -> String {
    sxe(
        "",
        &[Ext::Media(
            "(max-width:600px)",
            "grid-column:1;grid-row:2;padding:0;border:0",
        )],
    )
}
pub(crate) fn adm_td_likes() -> String {
    sxe(
        "",
        &[Ext::Media(
            "(max-width:600px)",
            "grid-column:2;grid-row:2;padding:0;border:0;text-align:right",
        )],
    )
}
pub(crate) fn adm_td_actions() -> String {
    sxe(
        "",
        &[Ext::Media(
            "(max-width:600px)",
            "grid-column:1 / -1;grid-row:3;padding:0;border:0",
        )],
    )
}
pub(crate) fn adm_th() -> String {
    sx("padding:11px 14px;border-bottom:1px solid var(--line);color:var(--muted);font-size:11px;font-weight:600;letter-spacing:.04em;text-transform:uppercase;text-align:left;white-space:nowrap")
}
pub(crate) fn adm_td() -> String {
    sx("padding:10px 14px;border-bottom:1px solid #d8b96d22;vertical-align:middle")
}
pub(crate) fn adm_td_num() -> String {
    sxe(
        "color:var(--muted);font-variant-numeric:tabular-nums;white-space:nowrap",
        &[Ext::Media("(max-width:600px)", "display:none")],
    )
}
pub(crate) fn adm_name_cell() -> String {
    sx("display:flex;align-items:center;gap:10px;min-width:0")
}
pub(crate) fn adm_row_actions() -> String {
    sx("display:flex;flex-wrap:wrap;align-items:center;justify-content:flex-end;gap:6px")
}
pub(crate) fn adm_table_foot() -> String {
    sx("margin:10px 2px 0;color:var(--muted);font-size:12px;line-height:1.5")
}
pub(crate) fn adm_sr_only() -> String {
    sx("position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap")
}

// Лента поздравлений: повторяемые наборы inline-стилей собраны в именованные части.
pub(crate) fn feed_section() -> String {
    sx("width:100%;margin:20px 0 8px")
}
pub(crate) fn feed_tabs() -> String {
    sx("display:flex;align-items:center;gap:8px;margin-bottom:14px")
}
pub(crate) fn feed_count() -> String {
    sx("margin-left:auto;font-size:12px;color:var(--muted)")
}
pub(crate) fn feed_empty() -> String {
    sx("margin:0;padding:18px;border:1px solid var(--line);border-radius:14px;color:var(--muted);text-align:center")
}
pub(crate) fn feed_items() -> String {
    sx("display:flex;flex-direction:column;gap:9px")
}
pub(crate) fn feed_card() -> String {
    sx("display:flex;align-items:center;gap:10px;padding:10px;border:1px solid var(--line);border-radius:14px;background:#071e19a8")
}
pub(crate) fn feed_open_button() -> String {
    sx("display:flex;align-items:flex-start;gap:10px;flex:1;min-width:0;padding:0;text-align:left;border:0;background:transparent;color:var(--cream)")
}
pub(crate) fn feed_text() -> String {
    sx("display:flex;flex-direction:column;gap:5px;min-width:0")
}
pub(crate) fn feed_name() -> String {
    sx("font-size:13px;color:var(--gold)")
}
pub(crate) fn feed_message() -> String {
    sx("font-size:13px;line-height:1.45;color:#d9e3da;display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:3;overflow:hidden")
}
pub(crate) fn voting_message() -> String {
    sx("font-size:13px;line-height:1.55;color:#d9e3da;display:block;overflow:visible;white-space:pre-wrap;overflow-wrap:anywhere")
}
pub(crate) fn feed_like_button() -> String {
    sxe("position:relative;display:flex;flex:none;flex-direction:column;align-items:center;justify-content:center;gap:2px;width:96px;height:96px;min-width:96px;padding:4px;border:0;border-radius:16px;background:transparent", &[Ext::Media("(max-width:760px)", "width:84px;height:84px;min-width:84px")])
}
/// Крупное SVG-сердце: единственный источник размера (атрибуты `width`/`height` не дублируются).
pub(crate) fn heart_svg() -> String {
    sx("display:block;flex:none;width:84px;height:84px;min-width:84px;min-height:84px")
}
pub(crate) fn like_heart_stack() -> String {
    sxe("position:relative;z-index:1;display:inline-grid;place-items:center;width:84px;height:84px;color:#e8e0d1;line-height:1;transition:color .18s ease;filter:drop-shadow(0 3px 8px #0005)", &[Ext::Media("(max-width:760px)", "width:72px;height:72px"), Ext::Media("(prefers-reduced-motion:reduce)", "transition:none")])
}

pub(crate) fn like_button_liked() -> String {
    sx("color:#ff4058")
}

pub(crate) fn like_celebration() -> String {
    sx("position:absolute;inset:0;z-index:2;pointer-events:none;overflow:visible")
}

pub(crate) fn like_trail_heart(index: usize) -> String {
    let (x, y, delay, scale) = match index {
        0 => ("-25px", "-42px", "0ms", ".72"),
        1 => ("22px", "-54px", "90ms", ".58"),
        2 => ("-5px", "-66px", "160ms", ".48"),
        _ => ("34px", "-34px", "220ms", ".64"),
    };
    sxe(
        &format!("position:absolute;left:50%;top:50%;color:#ff7182;font-size:17px;line-height:1;opacity:0;text-shadow:0 0 10px #ff536a88;--trail-x:{x};--trail-y:{y};--trail-scale:{scale};animation:like-heart-trail 900ms {delay} ease-out forwards"),
        &[Ext::Media("(prefers-reduced-motion:reduce)", "display:none;animation:none")],
    )
}

pub(crate) fn ornament_filled_glow() -> String {
    sxe(
        "animation:ornament-gold-glow 2.8s ease-in-out infinite",
        &[
            // Центр градиента прозрачен: ореол не перекрывает сам шар и номер.
            Ext::Pseudo("::before", "content:\"\";position:absolute;inset:-70%;border-radius:50%;pointer-events:none;background:radial-gradient(circle closest-side,transparent 38%,#ffd86bcc 44%,#f2b84655 68%,transparent 100%);animation:var(--halo-animation,ornament-halo-flicker 2.4s ease-in-out var(--halo-delay,0s) infinite)"),
            Ext::Media(
                "(prefers-reduced-motion:reduce)",
                "animation:none;--halo-animation:none",
            ),
        ],
    )
}
pub(crate) fn like_glow() -> String {
    sxe("position:absolute;z-index:0;inset:5px;border-radius:50%;background:#ff788566;filter:blur(9px);box-shadow:0 0 14px 5px #ff788566;pointer-events:none;animation:like-pending-pulse 650ms ease-in-out infinite alternate", &[Ext::Media("(prefers-reduced-motion:reduce)", "animation:none")])
}
pub(crate) fn presentation_like_control() -> String {
    sxe("display:flex;flex-direction:column;align-items:center;justify-content:center;gap:3px;margin:8px auto 0;color:#ff4058;filter:drop-shadow(0 0 14px #ff405855)", &[Ext::Media("(max-width:760px)", "margin-top:5px")])
}

pub(crate) fn presentation_like_count() -> String {
    sxe("display:inline-flex;align-items:center;justify-content:center;color:#ff8790;font-size:19px;font-weight:700;font-variant-numeric:tabular-nums;text-shadow:0 0 14px #ff788544", &[Ext::Media("(max-width:760px)", "font-size:17px")])
}

// Нижняя CTA-панель участника и её основные действия.
pub(crate) fn cta_panel() -> String {
    sx("display:flex;gap:10px;width:100%;position:sticky;bottom:-24px;z-index:5;margin:22px 0 0;padding:20px 14px calc(14px + env(safe-area-inset-bottom));border:1px solid var(--line);border-radius:18px;background:linear-gradient(180deg,#071e1900 0%,#071e19f5 22%,#071e19f5 100%);backdrop-filter:blur(8px);box-shadow:0 -10px 24px #071e1988;flex-wrap:wrap")
}
pub(crate) fn cta_primary() -> String {
    sx("flex:1 1 160px;min-height:46px;padding:11px 16px;border:1px solid var(--gold);border-radius:999px;background:linear-gradient(120deg,#f0d58d,var(--gold-2));color:var(--ink);font-weight:700")
}
pub(crate) fn cta_secondary() -> String {
    sx("flex:1 1 160px;min-height:46px;padding:11px 16px;border:1px solid #f8e9c4aa;border-radius:999px;background:transparent;color:var(--cream);font-weight:700")
}
pub(crate) fn writing_greeting_label() -> String {
    sx("flex:1;min-width:0;font-size:15px;font-weight:600;color:var(--gold)")
}
pub(crate) fn writing_view_button() -> String {
    sx("display:grid;place-items:center;flex:0 0 40px;width:40px;height:40px;padding:0;border:1px solid #f8e9c4aa;border-radius:50%;background:#0b2c24;color:var(--gold);font-size:19px;cursor:pointer")
}

// Гостевой лендинг: карточка входа и её типографика.
pub(crate) fn guest_invitation_panel() -> String {
    sx("width:min(100%,520px);margin:0 auto;padding:24px;border:1px solid var(--line);border-radius:18px;background:#071e19d9")
}
pub(crate) fn guest_invitation_title() -> String {
    sx("margin:0 0 8px;font:600 24px 'Playfair Display',serif;color:var(--gold)")
}
pub(crate) fn guest_invitation_description() -> String {
    sx("margin:0 0 16px;color:#c3d5c9;font-size:14px;line-height:1.5")
}
pub(crate) fn guest_invitation_label() -> String {
    sx("display:block;text-align:left;margin:0 0 12px")
}

// Админка: заголовки деталей кампании и подписи KPI.
pub(crate) fn adm_detail_title() -> String {
    sx("font-size:clamp(26px,3vw,34px);margin:8px 0 4px")
}
pub(crate) fn adm_detail_subtitle() -> String {
    sx("margin:0;color:var(--muted)")
}
pub(crate) fn adm_kpi_label() -> String {
    sx("color:var(--muted);font-size:12px")
}

// Админка: список приглашений и компактные элементы строки.
pub(crate) fn adm_invitation_menu() -> String {
    sx("flex-basis:100%")
}

/// Базовый SVG масштабируется по размеру шрифта родительского контрола.
pub(crate) fn icon() -> String {
    sx("display:block;width:1em;height:1em;flex:none;overflow:visible")
}

/// Стабильная обёртка для SVG, обновляемого через signal.
pub(crate) fn icon_slot() -> String {
    sx("display:inline-flex;align-items:center;justify-content:center;width:1em;height:1em;flex:none;line-height:1;vertical-align:middle")
}

// Админка: страница «Ссылки кампании» (шаблон «обновлённый UI»). Светлая палитра шаблона
// ограничена самой страницей; мобильная раскладка включается при ширине до 640px.
// Карточная раскладка: на телефонах и на средних экранах (900–1120px), где рядом с боковой панелью
// 320px+24px остаётся меньше ~600px под десктопную таблицу и кнопки действий вылезали бы за край.
const LK_MOBILE: &str = "(max-width:640px), (min-width:901px) and (max-width:1120px)";
// Колонки десктопной таблицы (общие для шапки и строк, чтобы они не расходились).
// Имя участника сжимается (minmax(0,1fr)) вместо того, чтобы выталкивать кнопки за край;
// статус и действия имеют фиксированную ширину: чип не переносится, две кнопки 44px + зазор 4px.
macro_rules! lk_cols {
    () => {
        "44px minmax(0,1fr) 48px 72px 138px 92px"
    };
}

pub(crate) fn lk_sheet() -> String {
    sxe(
        "display:flex;flex-direction:column;gap:20px;padding:28px;border-radius:var(--r);background:#F6F4EE;color:#1F2A24;font-family:Inter,system-ui,-apple-system,'Segoe UI',sans-serif;text-align:left;box-sizing:border-box",
        &[Ext::Media(LK_MOBILE, "padding:18px 14px;gap:14px")],
    )
}
pub(crate) fn lk_top() -> String {
    sxe(
        "display:flex;align-items:flex-end;justify-content:space-between;gap:24px",
        &[Ext::Media(
            LK_MOBILE,
            "flex-direction:column;align-items:stretch;gap:14px",
        )],
    )
}
pub(crate) fn lk_kicker() -> String {
    sx("font-size:12px;font-weight:600;letter-spacing:.08em;color:#5E6A62")
}
pub(crate) fn lk_title() -> String {
    sxe(
        "margin:4px 0 0;font:700 28px/1.2 Inter,system-ui,-apple-system,'Segoe UI',sans-serif;color:#1F2A24;text-align:left",
        &[Ext::Media(LK_MOBILE, "font-size:26px")],
    )
}
pub(crate) fn lk_subtitle() -> String {
    sxe(
        "margin:4px 0 0;font-size:14px;color:#5E6A62",
        &[Ext::Media(LK_MOBILE, "font-size:13.5px")],
    )
}
pub(crate) fn lk_primary() -> String {
    sxe(
        "height:44px;padding:0 16px;border:1px solid #1F6B45;background:#1F6B45;color:#fff;border-radius:10px;font:inherit;font-size:14px;font-weight:600;display:flex;align-items:center;justify-content:center;gap:8px;cursor:pointer",
        &[
            Ext::Pseudo(":hover", "filter:brightness(1.08)"),
            Ext::Media(LK_MOBILE, "height:48px;border-radius:12px;font-size:15px"),
        ],
    )
}
pub(crate) fn lk_table() -> String {
    sxe(
        "background:#fff;border:1px solid #E4E0D4;border-radius:16px;min-width:0;max-width:100%;box-sizing:border-box",
        &[Ext::Media(
            LK_MOBILE,
            "background:transparent;border:0;display:flex;flex-direction:column;gap:10px",
        )],
    )
}
pub(crate) fn lk_head() -> String {
    sxe(
        concat!(
            "display:grid;grid-template-columns:",
            lk_cols!(),
            ";align-items:center;gap:12px;padding:0 16px;min-height:40px;box-sizing:border-box;border-bottom:1px solid #EEEBE0;border-radius:16px 16px 0 0;background:#FBFAF6;font-size:12px;font-weight:600;letter-spacing:.06em;color:#5E6A62"
        ),
        &[Ext::Media(LK_MOBILE, "display:none")],
    )
}
pub(crate) fn lk_row() -> String {
    sxe(
        concat!(
            "display:grid;grid-template-columns:",
            lk_cols!(),
            ";align-items:center;gap:12px;padding:12px 16px;min-height:72px;box-sizing:border-box;border-bottom:1px solid #EEEBE0;position:relative"
        ),
        &[Ext::Media(
            LK_MOBILE,
            "display:flex;flex-wrap:wrap;align-items:center;gap:8px 12px;padding:12px;min-height:0;background:#fff;border:1px solid #E4E0D4;border-radius:14px",
        )],
    )
}
/// Ячейка только для десктопной сетки (на мобильном заменена «пилюлями»).
pub(crate) fn lk_cell() -> String {
    sxe(
        "font-size:14px;color:#5E6A62;display:flex;align-items:center;gap:6px;min-width:0",
        &[Ext::Media(LK_MOBILE, "display:none")],
    )
}
/// Блок только для мобильной карточки.
pub(crate) fn lk_meta() -> String {
    sxe(
        "display:none;gap:8px;flex-wrap:wrap;flex-basis:100%",
        &[Ext::Media(LK_MOBILE, "display:flex")],
    )
}
pub(crate) fn lk_pill() -> String {
    sx("display:inline-flex;align-items:center;gap:5px;font-size:12.5px;color:#5E6A62;background:#F4F2EA;border-radius:8px;padding:4px 9px")
}
pub(crate) fn lk_avatar() -> String {
    sx("width:44px;height:44px;border-radius:50%;display:grid;place-items:center;font-weight:600;font-size:15px;color:#1F4A33;flex:none;object-fit:cover;box-sizing:border-box")
}
pub(crate) fn lk_avatar_empty() -> String {
    sx("width:44px;height:44px;border-radius:50%;display:grid;place-items:center;font-weight:600;font-size:13px;color:#5E6A62;flex:none;box-sizing:border-box;background:#fff;border:1.5px dashed #B9B4A4")
}
pub(crate) fn lk_who() -> String {
    sx("flex:1;min-width:0")
}
pub(crate) fn lk_name(muted: bool) -> String {
    sx(if muted {
        "font-size:15px;font-weight:500;color:#5E6A62;overflow-wrap:normal;word-break:normal"
    } else {
        "font-size:15px;font-weight:600;color:#1F2A24;overflow-wrap:normal;word-break:normal"
    })
}
pub(crate) fn lk_sub() -> String {
    sx("font-size:13px;color:#5E6A62;margin-top:2px")
}
pub(crate) fn lk_chip(tone: &'static str) -> String {
    let colors = match tone {
        "ok" => "background:#E3F1E8;color:#17553A",
        "wait" => "background:#F3ECD2;color:#6B5A1E",
        _ => "background:#ECEAE2;color:#4B5750",
    };
    sx(&format!(
        "display:inline-block;padding:5px 10px;border-radius:999px;font-size:12.5px;font-weight:600;white-space:nowrap;{colors}"
    ))
}
pub(crate) fn lk_actions() -> String {
    sx("display:flex;flex:none;gap:4px;justify-content:flex-end;position:relative;margin-left:auto")
}
pub(crate) fn lk_icon_button() -> String {
    sxe(
        "width:44px;height:44px;flex:none;border:1px solid #D9D5C8;background:#fff;border-radius:10px;display:grid;place-items:center;color:#2B3A31;cursor:pointer;position:relative;padding:0",
        &[
            Ext::Pseudo(":hover", "background:#F1EFE6"),
            Ext::Pseudo(":disabled", "opacity:.45;cursor:not-allowed;background:#fff"),
        ],
    )
}
pub(crate) fn lk_tip() -> String {
    sx("position:absolute;right:56px;top:-8px;background:#1F2A24;color:#fff;font-size:12px;font-weight:500;padding:5px 9px;border-radius:7px;white-space:nowrap;z-index:6;pointer-events:none")
}
pub(crate) fn lk_hint() -> String {
    sx("font-size:12px;color:#5E6A62;line-height:1.35")
}
/// Выпадающее меню (десктоп); на мобильном вместо него нижний лист.
pub(crate) fn lk_menu() -> String {
    sxe(
        "position:absolute;right:20px;top:62px;width:272px;background:#fff;border:1px solid #D9D5C8;border-radius:12px;box-shadow:0 10px 28px rgba(31,42,36,.16);padding:6px;z-index:5;box-sizing:border-box",
        &[Ext::Media(LK_MOBILE, "display:none")],
    )
}
pub(crate) fn lk_menu_item() -> String {
    sxe(
        "display:flex;align-items:center;gap:10px;width:100%;min-height:44px;padding:0 12px;border:0;background:none;border-radius:8px;font:inherit;font-size:14px;color:#1F2A24;text-align:left;cursor:pointer",
        &[Ext::Pseudo(":hover", "background:#F4F2EA")],
    )
}
pub(crate) fn lk_menu_hint() -> String {
    sx("font-size:12px;color:#5E6A62;line-height:1.35;padding:2px 12px 8px 42px")
}
/// Прозрачная подложка: клик вне меню закрывает его.
pub(crate) fn lk_backdrop() -> String {
    sxe(
        "position:fixed;inset:0;z-index:4;background:transparent;border:0;padding:0;cursor:default",
        &[Ext::Media(LK_MOBILE, "display:none")],
    )
}
pub(crate) fn lk_sheet_overlay() -> String {
    sxe(
        "display:none;position:fixed;inset:0;z-index:50;background:rgba(31,42,36,.42);align-items:flex-end",
        &[Ext::Media(LK_MOBILE, "display:flex")],
    )
}
pub(crate) fn lk_sheet_panel() -> String {
    sx("width:100%;box-sizing:border-box;background:#F6F4EE;border-radius:18px 18px 0 0;padding:12px 16px calc(16px + env(safe-area-inset-bottom,0px));display:flex;flex-direction:column;gap:10px;color:#1F2A24;font-family:Inter,system-ui,-apple-system,'Segoe UI',sans-serif")
}
pub(crate) fn lk_sheet_handle() -> String {
    sx("width:40px;height:4px;border-radius:2px;background:#D2CEC0;margin:0 auto 4px")
}
pub(crate) fn lk_sheet_button(center: bool) -> String {
    sxe(
        if center {
            "display:flex;align-items:center;justify-content:center;gap:12px;width:100%;min-height:52px;padding:0 14px;border:1px solid #D9D5C8;background:#fff;border-radius:12px;font:inherit;font-size:15px;font-weight:500;color:#1F2A24;cursor:pointer"
        } else {
            "display:flex;align-items:center;gap:12px;width:100%;min-height:52px;padding:0 14px;border:1px solid #D9D5C8;background:#fff;border-radius:12px;font:inherit;font-size:15px;font-weight:600;color:#1F2A24;cursor:pointer"
        },
        &[Ext::Pseudo(":hover", "background:#F1EFE6")],
    )
}
pub(crate) fn lk_foot() -> String {
    sx("font-size:13px;color:#5E6A62")
}
pub(crate) fn lk_state() -> String {
    sx("margin:0;padding:24px 20px;font-size:14px;color:#5E6A62")
}

// ---- Админка: панель фаз кампании (Writing → Voting → Presentation) ----

pub(crate) fn ph_card() -> String {
    sxe(
        "display:flex;flex-direction:column;gap:16px;padding:22px;border-radius:var(--r);background:#F6F4EE;color:#1F2A24;font-family:Inter,system-ui,-apple-system,'Segoe UI',sans-serif;text-align:left;box-sizing:border-box",
        &[Ext::Media(LK_MOBILE, "padding:16px 14px;gap:14px")],
    )
}
pub(crate) fn ph_steps() -> String {
    sxe(
        "list-style:none;margin:0;padding:0;display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px",
        &[Ext::Media(LK_MOBILE, "grid-template-columns:1fr")],
    )
}
/// `kind`: `now` | `done` | `todo`.
pub(crate) fn ph_step(kind: &'static str) -> String {
    sx(match kind {
        "now" => "display:flex;gap:12px;align-items:center;padding:12px 14px;border-radius:12px;border:1px solid #1F6B45;background:#E6EFE8",
        "done" => "display:flex;gap:12px;align-items:center;padding:12px 14px;border-radius:12px;border:1px solid #D9D5C8;background:#fff",
        _ => "display:flex;gap:12px;align-items:center;padding:12px 14px;border-radius:12px;border:1px solid #D9D5C8;background:#fff;opacity:.6",
    })
}
pub(crate) fn ph_step_dot(kind: &'static str) -> String {
    sx(match kind {
        "todo" => "width:32px;height:32px;border-radius:50%;display:grid;place-items:center;flex:none;font-size:14px;font-weight:700;background:#EAE6DA;color:#5E6A62",
        _ => "width:32px;height:32px;border-radius:50%;display:grid;place-items:center;flex:none;font-size:14px;font-weight:700;background:#1F6B45;color:#fff",
    })
}
pub(crate) fn ph_step_label() -> String {
    sx("font-size:15px;font-weight:600")
}
pub(crate) fn ph_step_sub() -> String {
    sx("font-size:12.5px;color:#5E6A62;margin-top:2px")
}
/// `kind`: `success` | `warning` | `error`.
pub(crate) fn ph_notice(kind: &'static str) -> String {
    sx(match kind {
        "success" => "display:flex;align-items:center;gap:8px;padding:2px 4px 2px 16px;border-radius:12px;background:#E6EFE8;color:#1F6B45;font-size:14px;line-height:1.4",
        "warning" => "display:flex;align-items:center;gap:8px;padding:2px 4px 2px 16px;border-radius:12px;background:#FBF1D6;color:#7A5400;font-size:14px;line-height:1.4",
        _ => "display:flex;align-items:center;gap:8px;padding:2px 4px 2px 16px;border-radius:12px;background:#F8E3E3;color:#9B2C2C;font-size:14px;line-height:1.4",
    })
}
pub(crate) fn ph_notice_close() -> String {
    sx("min-width:44px;min-height:44px;border:0;background:none;font-size:20px;color:inherit;cursor:pointer")
}
pub(crate) fn ph_body() -> String {
    sx("display:flex;flex-direction:column;gap:14px;padding:20px;border:1px solid #D9D5C8;border-radius:16px;background:#fff")
}
pub(crate) fn ph_title() -> String {
    sx("margin:0;font:700 20px/1.25 Inter,system-ui,-apple-system,'Segoe UI',sans-serif;color:#1F2A24;text-align:left")
}
pub(crate) fn ph_text() -> String {
    sx("margin:0;font-size:14px;line-height:1.5;color:#5E6A62;text-align:left")
}
pub(crate) fn ph_track() -> String {
    sx("height:8px;border-radius:99px;background:#EAE6DA;overflow:hidden")
}
pub(crate) fn ph_fill() -> String {
    sx("height:100%;border-radius:99px;background:#1F6B45;transition:width .25s ease")
}
pub(crate) fn ph_row() -> String {
    sx("display:flex;align-items:center;gap:16px;flex-wrap:wrap")
}
pub(crate) fn ph_primary() -> String {
    sxe(
        "min-height:44px;padding:0 18px;border:1px solid #1F6B45;background:#1F6B45;color:#fff;border-radius:10px;font:inherit;font-size:14px;font-weight:600;cursor:pointer",
        &[Ext::Pseudo(
            ":disabled",
            "background:#EAE6DA;border-color:#D9D5C8;color:#7B847D;cursor:not-allowed",
        )],
    )
}
pub(crate) fn ph_secondary() -> String {
    sxe(
        "min-height:44px;padding:0 16px;border:1px solid #D9D5C8;background:#fff;color:#1F2A24;border-radius:10px;font:inherit;font-size:14px;font-weight:600;cursor:pointer",
        &[Ext::Pseudo(":disabled", "opacity:.5;cursor:not-allowed")],
    )
}
pub(crate) fn ph_hint() -> String {
    sx("margin:0;font-size:12.5px;color:#5E6A62;text-align:left")
}
pub(crate) fn ph_done_mark() -> String {
    sx("width:40px;height:40px;border-radius:50%;display:grid;place-items:center;flex:none;background:#1F6B45;color:#fff;font-size:20px")
}
pub(crate) fn ph_dialog_box() -> String {
    sxe(
        "position:relative;width:min(100%,440px);box-sizing:border-box;padding:28px 24px 22px;border-radius:16px;background:#F6F4EE;color:#1F2A24;box-shadow:0 25px 90px #0009;text-align:left;display:flex;flex-direction:column;gap:14px;font-family:Inter,system-ui,-apple-system,'Segoe UI',sans-serif",
        &[Ext::Media(LK_MOBILE, "padding:28px 16px 18px")],
    )
}
pub(crate) fn ph_dialog_actions() -> String {
    sx("display:flex;gap:10px;justify-content:flex-end;flex-wrap:wrap")
}
