//! Inline SVG-иконки для интерфейса.
//!
//! Все иконки рисуются в сетке 24×24, красятся через `currentColor` и
//! масштабируются под `font-size` родителя (размер `1em`). Поэтому существующие
//! стили кнопок (`color`, `font-size`) продолжают управлять видом иконок.
//!
//! Иконка — это данные (`Icon` → список путей), а DOM строится одной функцией.
//! Чтобы добавить иконку: вариант в `Icon`, константа с путями, ветка в
//! `shapes()` и `name()`.

use crate::prelude::*;
use crate::styles;
use futures_signals::signal::Signal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Volume,
    Mute,
    /// Used by the upcoming anonymous voting card controls.
    #[allow(dead_code)]
    HeartOutline,
    Eye,
}

impl Icon {
    #[cfg(test)]
    pub(crate) const ALL: [Icon; 8] = [
        Icon::Play,
        Icon::Pause,
        Icon::Prev,
        Icon::Next,
        Icon::Volume,
        Icon::Mute,
        Icon::HeartOutline,
        Icon::Eye,
    ];

    /// Стабильное имя для `data-icon`: удобно проверять в e2e-тестах.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Icon::Play => "play",
            Icon::Pause => "pause",
            Icon::Prev => "prev",
            Icon::Next => "next",
            Icon::Volume => "volume",
            Icon::Mute => "mute",
            Icon::HeartOutline => "heart-outline",
            Icon::Eye => "eye",
        }
    }

    fn shapes(self) -> &'static [Shape] {
        match self {
            Icon::Play => PLAY,
            Icon::Pause => PAUSE,
            Icon::Prev => PREV,
            Icon::Next => NEXT,
            Icon::Volume => VOLUME,
            Icon::Mute => MUTE,
            Icon::HeartOutline => HEART_OUTLINE,
            Icon::Eye => EYE_OUTLINE,
        }
    }
}

#[derive(Clone, Copy)]
enum Paint {
    /// Заливка цветом текста.
    Fill,
    /// Контур цветом текста; значение — толщина линии в единицах viewBox.
    Stroke(&'static str),
}

struct Shape {
    d: &'static str,
    paint: Paint,
}

const fn fill(d: &'static str) -> Shape {
    Shape {
        d,
        paint: Paint::Fill,
    }
}

const fn stroke(d: &'static str, width: &'static str) -> Shape {
    Shape {
        d,
        paint: Paint::Stroke(width),
    }
}

const SPEAKER: &str = "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5H4z";
const HEART_PATH: &str = "M12 20.5s-8-4.9-8-10.6C4 6.9 6 5 8.3 5c1.5 0 2.9.8 3.7 2 .8-1.2 2.2-2 3.7-2C18 5 20 6.9 20 9.9c0 5.7-8 10.6-8 10.6z";

const PLAY: &[Shape] = &[fill("M8 5v14l11-7z")];
const PAUSE: &[Shape] = &[fill("M6 5h4v14H6zM14 5h4v14h-4z")];
const PREV: &[Shape] = &[fill("M6 5h2v14H6zM19 5v14L9.5 12z")];
const NEXT: &[Shape] = &[fill("M16 5h2v14h-2zM5 5v14l9.5-7z")];
const VOLUME: &[Shape] = &[
    fill(SPEAKER),
    stroke("M15.5 9a4 4 0 0 1 0 6", "1.8"),
    stroke("M18 6.5a8 8 0 0 1 0 11", "1.8"),
];
const MUTE: &[Shape] = &[fill(SPEAKER), stroke("M16 9.5l5 5M21 9.5l-5 5", "1.8")];
const HEART_OUTLINE: &[Shape] = &[stroke(HEART_PATH, "2")];
const EYE_OUTLINE: &[Shape] = &[
    stroke(
        "M2.5 12s3.3-6 9.5-6 9.5 6 9.5 6-3.3 6-9.5 6-9.5-6-9.5-6z",
        "2",
    ),
    stroke("M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z", "2"),
];

fn shape_dom(shape: &Shape) -> Dom {
    svg!("path", {
        .attr("d", shape.d)
        .apply(|builder| match shape.paint {
            Paint::Fill => builder.attr("fill", "currentColor"),
            Paint::Stroke(width) => builder
                .attr("fill", "none")
                .attr("stroke", "currentColor")
                .attr("stroke-width", width)
                .attr("stroke-linecap", "round")
                .attr("stroke-linejoin", "round"),
        })
    })
}

/// Статичная иконка. Декоративная: у кнопки должен быть свой `aria-label`.
pub(crate) fn icon(kind: Icon) -> Dom {
    svg!("svg", {
        .class(styles::icon())
        .attr("viewBox", "0 0 24 24")
        .attr("width", "1em")
        .attr("height", "1em")
        .attr("aria-hidden", "true")
        .attr("focusable", "false")
        .attr("data-icon", kind.name())
        .children(kind.shapes().iter().map(shape_dom))
    })
}

/// Иконка, зависящая от сигнала (пауза/плей, звук/mute, лайк).
/// Перерисовывается только при реальной смене иконки; кнопка вокруг остаётся тем же узлом.
pub(crate) fn icon_signal(kind: impl Signal<Item = Icon> + 'static) -> Dom {
    html!("span", {
        .class(styles::icon_slot())
        .child_signal(kind.dedupe().map(|kind| Some(icon(kind))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_icon_has_at_least_one_shape() {
        assert!(Icon::ALL.iter().all(|icon| !icon.shapes().is_empty()));
    }

    #[test]
    fn icon_names_are_unique() {
        let names: HashSet<_> = Icon::ALL.iter().map(|icon| icon.name()).collect();
        assert_eq!(names.len(), Icon::ALL.len());
    }
}
