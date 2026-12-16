use axum::Extension;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::config::AppConfig;
use crate::extract::Lang;
use crate::language::Language;
use crate::models::blog_post::BlogPost;
use crate::state::AppState;
use crate::translations::Translations;

/// Pages that exist in every language, with their crawl hints.
const STATIC_PAGES: [(&str, &str, &str); 13] = [
    ("", "weekly", "1.0"),
    ("me", "monthly", "0.9"),
    ("ds2000", "monthly", "0.9"),
    ("ds2000/download", "weekly", "0.8"),
    ("ds2000/install", "monthly", "0.7"),
    ("ds2000/discord-setup", "monthly", "0.7"),
    ("ds2000/source", "monthly", "0.6"),
    ("blog", "weekly", "0.8"),
    ("contact", "yearly", "0.7"),
    ("ds2000/terms-of-service", "yearly", "0.5"),
    ("ds2000/privacy-policy", "yearly", "0.5"),
    ("ds2000/code-signing", "yearly", "0.5"),
    ("ds2000/trademark", "yearly", "0.5"),
];

/// `GET /sitemap.xml`
///
/// Generated from the routing table and the blog data, so blog posts are
/// included and entries cannot drift away from the site as it changes.
pub async fn sitemap(Extension(state): Extension<AppState>) -> Response {
    let body = render_sitemap(&state.config, state.blog.posts());
    xml_response(body)
}

/// `GET /robots.txt`
pub async fn robots(Extension(state): Extension<AppState>) -> Response {
    let body = render_robots(&state.config);
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
        ],
        body,
    )
        .into_response()
}

/// `GET /{lang}/blog/feed.xml`
///
/// RSS 2.0 feed of the blog in one language, so readers and aggregators
/// pick up new posts without visiting the site.
pub async fn feed(Lang(lang): Lang, Extension(state): Extension<AppState>) -> Response {
    let body = render_feed(&state.config, &state.translations, lang, state.blog.posts());
    feed_response(body)
}

fn feed_response(body: String) -> Response {
    content_response(body, "application/rss+xml; charset=utf-8")
}

fn xml_response(body: String) -> Response {
    content_response(body, "application/xml; charset=utf-8")
}

fn content_response(body: String, content_type: &'static str) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
        ],
        body,
    )
        .into_response()
}

pub fn render_robots(config: &AppConfig) -> String {
    format!(
        "# Robots.txt for Mechardo Labs\n\
         User-agent: *\n\
         Allow: /\n\n\
         Sitemap: {}\n",
        config.url("sitemap.xml")
    )
}

pub fn render_sitemap(config: &AppConfig, posts: &[BlogPost]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\"\n\
         \x20       xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n",
    );

    for (path, changefreq, priority) in STATIC_PAGES {
        for language in Language::ALL {
            xml.push_str(&url_entry(
                config, language, path, None, changefreq, priority,
            ));
        }
    }

    for post in posts {
        let path = format!("blog/{}", post.url_slug());
        let lastmod = post.modified().format("%Y-%m-%d").to_string();
        for language in Language::ALL {
            xml.push_str(&url_entry(
                config,
                language,
                &path,
                Some(&lastmod),
                "monthly",
                "0.6",
            ));
        }
    }

    xml.push_str("</urlset>\n");
    xml
}

pub fn render_feed(
    config: &AppConfig,
    translations: &Translations,
    lang: Language,
    posts: &[BlogPost],
) -> String {
    let blog_url = page_url(config, lang, "blog");
    let feed_url = page_url(config, lang, "blog/feed.xml");
    let description = translations.text_or(lang, "meta.blog.description", "");

    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n\
         \x20   <channel>\n",
    );
    xml.push_str("        <title>Mechardo Labs - Blog</title>\n");
    xml.push_str(&format!("        <link>{}</link>\n", escape_xml(&blog_url)));
    xml.push_str(&format!(
        "        <description>{}</description>\n",
        escape_xml(description)
    ));
    xml.push_str(&format!("        <language>{}</language>\n", lang.as_str()));
    xml.push_str(&format!(
        "        <atom:link href=\"{}\" rel=\"self\" type=\"application/rss+xml\"/>\n",
        escape_xml(&feed_url)
    ));
    if let Some(latest) = posts.iter().map(BlogPost::modified).max() {
        xml.push_str(&format!(
            "        <lastBuildDate>{}</lastBuildDate>\n",
            latest.to_rfc2822()
        ));
    }

    for post in posts {
        let url = page_url(config, lang, &format!("blog/{}", post.url_slug()));
        let summary = post
            .get_description(lang)
            .or(post.get_summary(lang))
            .unwrap_or("");
        xml.push_str("        <item>\n");
        xml.push_str(&format!(
            "            <title>{}</title>\n",
            escape_xml(post.get_title(lang))
        ));
        xml.push_str(&format!("            <link>{}</link>\n", escape_xml(&url)));
        xml.push_str(&format!(
            "            <guid isPermaLink=\"true\">{}</guid>\n",
            escape_xml(&url)
        ));
        xml.push_str(&format!(
            "            <pubDate>{}</pubDate>\n",
            post.date.to_rfc2822()
        ));
        if !summary.is_empty() {
            xml.push_str(&format!(
                "            <description>{}</description>\n",
                escape_xml(summary)
            ));
        }
        xml.push_str("        </item>\n");
    }

    xml.push_str("    </channel>\n</rss>\n");
    xml
}

fn url_entry(
    config: &AppConfig,
    language: Language,
    path: &str,
    lastmod: Option<&str>,
    changefreq: &str,
    priority: &str,
) -> String {
    let mut entry = String::from("    <url>\n");
    entry.push_str(&format!(
        "        <loc>{}</loc>\n",
        escape_xml(&page_url(config, language, path))
    ));

    for alternate in Language::ALL {
        entry.push_str(&format!(
            "        <xhtml:link rel=\"alternate\" hreflang=\"{}\" href=\"{}\"/>\n",
            alternate.as_str(),
            escape_xml(&page_url(config, alternate, path))
        ));
    }

    if let Some(lastmod) = lastmod {
        entry.push_str(&format!("        <lastmod>{}</lastmod>\n", lastmod));
    }
    entry.push_str(&format!(
        "        <changefreq>{}</changefreq>\n",
        changefreq
    ));
    entry.push_str(&format!("        <priority>{}</priority>\n", priority));
    entry.push_str("    </url>\n");
    entry
}

fn page_url(config: &AppConfig, language: Language, path: &str) -> String {
    if path.is_empty() {
        config.url(language.as_str())
    } else {
        config.url(&format!("{}/{}", language.as_str(), path))
    }
}

fn escape_xml(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blog_data::BlogStore;
    use std::path::Path;

    fn config() -> AppConfig {
        AppConfig::for_tests()
    }

    fn posts() -> Vec<BlogPost> {
        let store =
            BlogStore::load(Path::new("data"), Path::new("content")).expect("posts should load");
        store.posts().to_vec()
    }

    #[test]
    fn lists_every_page_in_every_language() {
        let config = config();
        let xml = render_sitemap(&config, &posts());
        for language in Language::ALL {
            assert!(xml.contains(&format!(
                "<loc>{}/{}</loc>",
                config.base_url,
                language.as_str()
            )));
            assert!(xml.contains(&format!(
                "<loc>{}/{}/ds2000/privacy-policy</loc>",
                config.base_url,
                language.as_str()
            )));
        }
    }

    #[test]
    fn includes_blog_posts_with_their_date() {
        let config = config();
        let posts = posts();
        let xml = render_sitemap(&config, &posts);
        let post = posts.first().expect("at least one post");
        assert!(xml.contains(&format!(
            "<loc>{}/es/blog/{}</loc>",
            config.base_url,
            post.url_slug()
        )));
        assert!(xml.contains(&format!(
            "<lastmod>{}</lastmod>",
            post.modified().format("%Y-%m-%d")
        )));
    }

    #[test]
    fn lists_posts_on_their_slug_only() {
        let config = config();
        let posts = posts();
        let xml = render_sitemap(&config, &posts);
        for post in posts.iter().filter(|post| post.slug.is_some()) {
            assert!(!xml.contains(&format!("/blog/{}<", post.id)));
        }
    }

    #[test]
    fn opens_and_closes_the_urlset() {
        let xml = render_sitemap(&config(), &[]);
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.trim_end().ends_with("</urlset>"));
        assert_eq!(
            xml.matches("<url>").count(),
            STATIC_PAGES.len() * Language::ALL.len()
        );
    }

    #[test]
    fn robots_points_at_the_generated_sitemap() {
        let config = config();
        let robots = render_robots(&config);
        assert!(robots.contains(&format!("Sitemap: {}/sitemap.xml", config.base_url)));
        assert!(!robots.contains("Disallow: /static/"));
    }

    #[test]
    fn feed_lists_every_post_on_its_slug() {
        let config = config();
        let posts = posts();
        let translations = Translations::load(std::path::Path::new("translations"));
        for language in Language::ALL {
            let xml = render_feed(&config, &translations, language, &posts);
            assert!(xml.starts_with("<?xml"));
            assert!(xml.trim_end().ends_with("</rss>"));
            assert_eq!(xml.matches("<item>").count(), posts.len());
            assert!(xml.contains(&format!(
                "<atom:link href=\"{}/{}/blog/feed.xml\"",
                config.base_url,
                language.as_str()
            )));
            for post in &posts {
                assert!(xml.contains(&format!(
                    "<link>{}/{}/blog/{}</link>",
                    config.base_url,
                    language.as_str(),
                    post.url_slug()
                )));
            }
        }
    }

    #[test]
    fn escapes_xml_entities() {
        assert_eq!(escape_xml("a&b<c>"), "a&amp;b&lt;c&gt;");
    }
}
