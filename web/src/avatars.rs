//! Предзагрузка аватарок.

use crate::prelude::*;

thread_local! {
    // Keep detached Image elements alive while the browser fetches avatars ahead of first use.
    static AVATAR_PRELOADS: RefCell<Vec<(String, web_sys::HtmlImageElement)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn clear_avatar_preloads() {
    AVATAR_PRELOADS.with(|preloads| preloads.borrow_mut().clear());
}

pub(crate) fn preload_avatar_images(greetings: &[Greeting]) {
    AVATAR_PRELOADS.with(|preloads| {
        let mut preloads = preloads.borrow_mut();
        for url in greetings
            .iter()
            .filter_map(|greeting| greeting.avatar_url.as_deref())
        {
            if preloads.iter().any(|(loaded_url, _)| loaded_url == url) {
                continue;
            }
            if let Ok(image) = web_sys::HtmlImageElement::new() {
                image.set_src(url);
                preloads.push((url.to_owned(), image));
            }
        }
    });
}
