use axum::Extension;
use axum::extract::Path;
use axum::response::{IntoResponse, Redirect, Response};
use rand::rng;
use rand::seq::IteratorRandom;
use serde_json::json;
use tracing::error;

use crate::extract::Lang;
use crate::json_ld;
use crate::language::Language;
use crate::models::blog_post::BlogPostView;
use crate::pages::{self, page_meta};
use crate::state::AppState;

/// How many other posts are suggested at the bottom of a post.
const RELATED_POSTS: usize = 2;
/// Search engines cut descriptions around this length.
const META_DESCRIPTION_CHARS: usize = 155;
/// Posts taken down in #45. Search engines had already indexed them, so they
/// move permanently to the blog index instead of answering 404.
const REMOVED_POSTS: [&str; 3] = ["1", "2", "3"];

pub async fn blog(Lang(lang): Lang, Extension(state): Extension<AppState>) -> Response {
    let posts = state.blog.posts();
    let posts_view = BlogPostView::from_posts(posts, lang);

    let meta = page_meta(&state, lang, "blog").path("blog");
    let schema = json_ld::webpage_schema(
        &state.config,
        lang,
        &meta.title,
        &meta.description,
        "Blog",
        &format!("{}/blog", lang.as_str()),
    );
    let meta = meta.schema(schema);

    let mut context = pages::base_context(&state, lang, &meta);
    context.insert("posts", &posts_view);

    pages::render(&state, "blog.html", &context, lang)
}

pub async fn blog_post(
    Lang(lang): Lang,
    Path((_lang, id)): Path<(String, String)>,
    Extension(state): Extension<AppState>,
) -> Response {
    let Some((post, current)) = state.blog.find(&id) else {
        if REMOVED_POSTS.contains(&id.as_str()) {
            return Redirect::permanent(&format!("/{}/blog", lang.as_str())).into_response();
        }
        return pages::not_found(&state, lang);
    };
    if !current {
        // An old numeric URL of a post that now has a slug.
        return Redirect::permanent(&format!("/{}/blog/{}", lang.as_str(), post.url_slug()))
            .into_response();
    }

    let view = BlogPostView::new(post, lang);

    let content = match post.route.as_deref() {
        Some(route) => match post_body(&state, route, lang) {
            Some(content) => content,
            None => return pages::server_error(&state, lang),
        },
        None => view.summary.clone().unwrap_or_default(),
    };

    let canonical_path = format!("blog/{}", view.slug);
    let description = truncate_chars(
        post.get_description(lang)
            .or(view.summary.as_deref())
            .unwrap_or(""),
        META_DESCRIPTION_CHARS,
    );
    let schema = json_ld::blog_post_schema(
        &state.config,
        lang,
        &view,
        &description,
        &format!("{}/{}", lang.as_str(), canonical_path),
    );
    let breadcrumbs = json_ld::breadcrumbs(
        &state.config,
        lang,
        &[
            (
                state.translations.text_or(lang, "page_titles.home", "Home"),
                "",
            ),
            (
                state.translations.text_or(lang, "page_titles.blog", "Blog"),
                "blog",
            ),
            (view.title.as_str(), canonical_path.as_str()),
        ],
    );

    let meta = page_meta(&state, lang, "blog_post")
        .title(view.title.as_str())
        .og_type("article")
        .path(canonical_path.as_str())
        .schema(json!([schema, breadcrumbs]));
    let meta = match post.og_image.as_deref() {
        Some(image) => meta.og_image(image),
        None => meta,
    };
    let meta = if description.is_empty() {
        meta
    } else {
        meta.description(description)
    };

    let related: Vec<BlogPostView> = state
        .blog
        .posts()
        .iter()
        .filter(|candidate| candidate.id != post.id)
        .choose_multiple(&mut rng(), RELATED_POSTS)
        .into_iter()
        .map(|post| BlogPostView::new(post, lang))
        .collect();

    let mut context = pages::base_context(&state, lang, &meta);
    context.insert("post", &view);
    context.insert("content", &content);
    context.insert("related_posts", &related);
    context.insert(
        "article_published",
        &view.date.format("%Y-%m-%d").to_string(),
    );
    context.insert(
        "article_modified",
        &view.modified.format("%Y-%m-%d").to_string(),
    );

    pages::render(&state, "blog_post.html", &context, lang)
}

/// Post body in the requested language, falling back to the default language
/// when a translation has not been written yet.
fn post_body(state: &AppState, route: &str, lang: Language) -> Option<String> {
    if let Some(content) = state.blog.content(route, lang) {
        return Some(content.to_string());
    }
    if lang == Language::default() {
        error!("No body available for post {}", route);
        return None;
    }
    match state.blog.content(route, Language::default()) {
        Some(content) => Some(content.to_string()),
        None => {
            error!("No body available for post {} in any language", route);
            None
        }
    }
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut truncated: String = text.chars().take(limit.saturating_sub(1)).collect();
    truncated = truncated.trim_end().to_string();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_short_text_untouched() {
        assert_eq!(truncate_chars("short", 10), "short");
        assert_eq!(truncate_chars("", 10), "");
    }

    #[test]
    fn truncates_on_character_boundaries() {
        let text = "á".repeat(200);
        let truncated = truncate_chars(&text, META_DESCRIPTION_CHARS);
        assert_eq!(truncated.chars().count(), META_DESCRIPTION_CHARS);
        assert!(truncated.ends_with('…'));
    }
}
