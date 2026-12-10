//! Движок стилей: декларации `prop:value;…` → `.style()` внутри `class!`.
//!
//! Классы генерируются Dominator-ом (хешированные имена), кешируются по строке
//! деклараций и не требуют `style.css`. Что нельзя выразить inline-стилем
//! (`:hover`, `:disabled`, `::backdrop`, `@media`, `@keyframes`), выносится в
//! дополнительные правила того же класса.

use dominator::{__internal::Pseudo, stylesheet_raw, ClassBuilder, StylesheetBuilder};
use std::{cell::RefCell, collections::HashMap};

thread_local! {
    static CACHE: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Дополнительное правило к классу.
pub(crate) enum Ext<'a> {
    /// Псевдокласс/псевдоэлемент: `Ext::Pseudo(":hover", "filter:brightness(1.2)")`.
    Pseudo(&'a str, &'a str),
    /// Медиазапрос: `Ext::Media("(max-width:600px)", "padding:10px")`.
    Media(&'a str, &'a str),
    /// Условное правило: `Ext::Supports("not selector(::-webkit-scrollbar)", "scrollbar-width:thin")`.
    #[allow(dead_code)]
    // скроллбар теперь глобальный; движок оставляет @supports для будущих правил
    Supports(&'a str, &'a str),
}

fn parse(decls: &str) -> Vec<(&str, &str)> {
    decls
        .split(';')
        .filter_map(|decl| decl.split_once(':'))
        .map(|(prop, value)| (prop.trim(), value.trim()))
        .filter(|(prop, value)| !prop.is_empty() && !value.is_empty())
        .collect()
}

macro_rules! apply_decls {
    ($builder:expr, $decls:expr) => {{
        let mut builder = $builder;
        for (prop, value) in parse($decls) {
            builder = match value.strip_suffix("!important") {
                Some(value) => builder.style_important(prop, value.trim()),
                None => builder.style(prop, value),
            };
        }
        builder
    }};
}

/// Класс из строки деклараций.
pub(crate) fn sx(decls: &str) -> String {
    sxe(decls, &[])
}

/// Класс из деклараций и дополнительных правил (hover, media, …).
pub(crate) fn sxe(decls: &str, ext: &[Ext]) -> String {
    let key = format!(
        "{decls}|{}",
        ext.iter()
            .map(|e| match e {
                Ext::Pseudo(s, d) => format!("p{s}{{{d}}}"),
                Ext::Media(q, d) => format!("m{q}{{{d}}}"),
                Ext::Supports(c, d) => format!("s{c}{{{d}}}"),
            })
            .collect::<String>()
    );
    if let Some(name) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return name;
    }
    let class = apply_decls!(ClassBuilder::__internal_new(None), decls);
    let name = class.__internal_class_name().to_string();
    for e in ext {
        if let Ext::Pseudo(selector, d) = e {
            let rule = StylesheetBuilder::__internal_new(Pseudo::new(&name, *selector));
            apply_decls!(rule, d).__internal_done();
        }
    }
    class.__internal_done();
    for e in ext {
        if let Ext::Media(query, d) = e {
            stylesheet_raw(format!("@media{query}{{.{name}{{{d}}}}}"));
        }
        if let Ext::Supports(condition, d) = e {
            stylesheet_raw(format!("@supports {condition}{{.{name}{{{d}}}}}"));
        }
    }
    CACHE.with(|c| c.borrow_mut().insert(key, name.clone()));
    name
}

/// Глобальное правило по селектору (только для элементов, `*`, `body`, `:root`).
pub(crate) fn global(selector: &str, decls: &str) {
    apply_decls!(StylesheetBuilder::__internal_new(selector), decls).__internal_done();
}

/// `@keyframes`, `@import` и прочие at-rules, которые нельзя выразить через `.style()`.
pub(crate) fn at_rule(css: &str) {
    stylesheet_raw(css);
}
