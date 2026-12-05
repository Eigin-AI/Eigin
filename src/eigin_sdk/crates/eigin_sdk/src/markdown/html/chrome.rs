use super::{Renderer, renderer::visible_text};
use scraper::{ElementRef, Html};
use std::collections::BTreeMap;
use unicode_segmentation::UnicodeSegmentation;
use url::Url;

type Links = BTreeMap<String, String>;

pub(super) fn useful(label: &str) -> bool {
    let lower = label.to_lowercase();
    ![
        "sign in",
        "sign up",
        "log in",
        "login",
        "log out",
        "logout",
        "search",
        "skip to content",
        "skip to main content",
        "subscribe",
        "learn more",
        "register",
        "menu",
        "settings",
        "cookie",
        "accept",
        "manage",
    ]
    .iter()
    .any(|s| lower.contains(s))
}

fn content(e: ElementRef) -> bool {
    matches!(e.value().name(), "main" | "article")
}

fn contains_content(e: ElementRef, depth: usize) -> bool {
    depth > 0
        && e.child_elements()
            .any(|c| content(c) || contains_content(c, depth - 1))
}

fn chrome(e: ElementRef) -> bool {
    match e.value().name() {
        "header" => {
            return !e
                .ancestors()
                .take(10)
                .filter_map(ElementRef::wrap)
                .any(|p| p.value().name() == "article");
        }
        "script" | "style" | "noscript" | "head" | "template" | "iframe" | "svg" | "form"
        | "button" | "select" | "nav" | "footer" | "aside" => return true,
        _ => (),
    }
    let attr = |name| e.attr(name).unwrap_or_default().to_lowercase();
    if matches!(
        attr("role").as_str(),
        "navigation"
            | "banner"
            | "complementary"
            | "contentinfo"
            | "search"
            | "menu"
            | "menubar"
            | "dialog"
            | "alertdialog"
    ) {
        return true;
    }
    let style = attr("style").replace(' ', "");
    style.contains("display:none")
        || style.contains("visibility:hidden")
        || ["aria-hidden", "hidden"]
            .iter()
            .any(|a| !attr(a).is_empty())
        || ["class", "id"].iter().any(|a| {
            attr(a).split(|c: char| !c.is_alphanumeric()).any(|s| {
                matches!(
                    s,
                    "navbar"
                        | "nav"
                        | "menu"
                        | "navigation"
                        | "sidebar"
                        | "breadcrumb"
                        | "breadcrumbs"
                        | "cookie"
                        | "cookies"
                        | "newsletter"
                        | "subscribe"
                        | "promo"
                        | "advert"
                        | "advertisement"
                        | "sponsor"
                        | "skip"
                        | "masthead"
                        | "share"
                        | "sharing"
                        | "popup"
                        | "modal"
                )
            })
        })
}

fn removable_chrome(e: ElementRef) -> bool {
    chrome(e) && !content(e) && !contains_content(e, 6)
}

impl Renderer {
    pub(super) fn strip_chrome(&self, doc: &mut Html) -> Links {
        let mut links = Links::new();
        let Some(body) = doc
            .root_element()
            .child_elements()
            .find(|e| e.value().name() == "body")
        else {
            return links;
        };
        let mut todo = vec![(body.id(), 0)];
        while let Some((id, depth)) = todo.pop() {
            let e = ElementRef::wrap(doc.tree.get(id).unwrap()).unwrap();
            if depth > 0 && removable_chrome(e) {
                self.harvest(e, &mut links);
                doc.tree.get_mut(id).unwrap().detach()
            } else {
                todo.extend(
                    e.children()
                        .rev()
                        .filter_map(ElementRef::wrap)
                        .map(|c| (c.id(), depth + 1)),
                )
            }
        }
        links
    }

    fn harvest(&self, e: ElementRef, links: &mut Links) {
        for a in e.descendent_elements().filter(|e| e.value().name() == "a") {
            if links.len() >= 120 {
                break;
            }
            let Some(href) = self.navigation_url(a) else {
                continue;
            };
            let label = visible_text(a);
            if !label.is_empty() && useful(&label) {
                links.entry(href).or_insert(label);
            }
        }
    }
    fn navigation_url(&self, a: ElementRef) -> Option<String> {
        let raw = a.attr("href")?.trim();
        if raw.starts_with('#') {
            return None;
        }
        let href = self.resolve(raw)?;
        let url = Url::parse(&href).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        if self
            .base
            .as_ref()
            .is_some_and(|base| !same_site(base, &url))
        {
            return None;
        }
        Some(href)
    }
}

pub(super) fn with_navigation(body: String, links: Links) -> String {
    let mut entries: Vec<_> = links
        .into_iter()
        .filter(|(href, _)| !body.contains(&format!("]({href})")))
        .collect();
    entries.sort_by(|a, b| a.1.cmp(&b.1));
    let labels = entries
        .into_iter()
        .take(30)
        .map(|(href, mut label)| {
            if label.graphemes(true).nth(60).is_some() {
                label = label.graphemes(true).take(57).collect::<String>() + "…"
            };
            format!("{label}: {href}")
        })
        .collect::<Vec<_>>();
    if labels.is_empty() {
        body
    } else {
        format!("Site navigation: {}\n\n{body}", labels.join(" · "))
    }
}

fn same_site(base: &Url, target: &Url) -> bool {
    let (Some(a), Some(b)) = (base.host_str(), target.host_str()) else {
        return false;
    };
    a == b || a.strip_prefix("www.") == Some(b) || b.strip_prefix("www.") == Some(a)
}
