//! The seams the private build uses to add Pro and Office features: extra
//! routes, background work, recorder retention, the update check. The public build ships none
//! (every public binary passes no extensions) and holds no licence or gating
//! code: paid features are absent from it, not switched off.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Router;
use netlantern_core::RecorderRetention;

use crate::state::AppState;

/// What `stop` returns: a future the host awaits on quit.
pub type StopFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

/// An add-on the host wires in. All methods have empty defaults.
pub trait Extension: Send + Sync {
    /// A simple lowercase identifier (`a-z`, `0-9`, `_`, starting with a
    /// letter). It names the extension's route prefix, `/api/x/<name>/`.
    fn name(&self) -> &'static str;

    /// Routes merged inside the guard and session layers, so they are as
    /// protected as the built-in ones. Every path must start with
    /// `/api/x/<name>/`; [`router_with`](crate::router_with) panics, naming
    /// the extension, when one does not.
    fn routes(&self) -> Router<AppState> {
        Router::new()
    }

    /// Called once the monitor and the recorder have started.
    fn start(&self, _state: &AppState) {}

    /// Awaited on quit, within the existing quit bound, before the recorder
    /// and the monitor stop (the reverse of start order). May be called more
    /// than once, so it must be safe to repeat.
    fn stop(&self) -> StopFuture {
        Box::pin(async {})
    }

    /// How long this extension wants recorder data kept. See
    /// [`largest_recorder_retention`].
    fn recorder_retention(&self) -> Option<RecorderRetention> {
        None
    }

    /// `true` when this extension's build has its own update channel. The
    /// public check asks about the free edition's releases, so when any
    /// extension says `true` the host withdraws it: no request is ever sent and
    /// the dashboard shows no update question, setting or banner.
    fn replaces_update_check(&self) -> bool {
        false
    }

    /// The edition's name, when it is not plain "Net Lantern" (like
    /// "Net Lantern Pro"). It titles the window, the tray icon and
    /// notifications. See [`product_name`].
    fn product_name(&self) -> Option<&'static str> {
        None
    }
}

/// The public build's name.
pub const PRODUCT_NAME: &str = "Net Lantern";

/// The name to show: the first extension's [`Extension::product_name`], or
/// [`PRODUCT_NAME`].
pub fn product_name(extensions: &[Arc<dyn Extension>]) -> &'static str {
    extensions
        .iter()
        .find_map(|e| e.product_name())
        .unwrap_or(PRODUCT_NAME)
}

/// The recorder retention to run with: per field (aggregates, episodes), the
/// largest of the public default and every extension's request. An extension
/// can lengthen retention, never shorten it below the default.
pub fn largest_recorder_retention(extensions: &[Arc<dyn Extension>]) -> RecorderRetention {
    extensions
        .iter()
        .filter_map(|e| e.recorder_retention())
        .fold(RecorderRetention::default(), |most, r| RecorderRetention {
            aggregates: most.aggregates.max(r.aggregates),
            episodes: most.episodes.max(r.episodes),
        })
}

/// A name is a simple lowercase identifier: it becomes a path segment.
fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Panics, naming the extension, unless its name is simple and every route it
/// declares is inside `/api/x/<name>/`.
pub(crate) fn check(extension: &dyn Extension, routes: &Router<AppState>) {
    let name = extension.name();
    assert!(
        valid_name(name),
        "extension {name:?} has an invalid name: use lowercase letters, digits and \
         underscores, starting with a letter"
    );
    let prefix = format!("/api/x/{name}/");
    for path in route_paths(routes) {
        assert!(
            path.starts_with(&prefix),
            "extension {name:?} declares the route {path:?}, outside its prefix {prefix}"
        );
    }
}

/// The paths a router declares. axum offers no way to list them, so this reads
/// them from the router's `Debug` text (`RouteId(n): "<path>"`); the unit test
/// below fails if an axum upgrade changes that.
fn route_paths(router: &Router<AppState>) -> Vec<String> {
    let text = format!("{router:?}");
    // Only the declared routes: the fallback router lists axum's own paths.
    let mut rest = text
        .split_once("path_router:")
        .and_then(|(_, after)| after.split("fallback_router:").next())
        .unwrap_or("");
    let mut paths = Vec::new();
    while let Some(at) = rest.find("RouteId(") {
        rest = &rest[at + "RouteId(".len()..];
        let Some(quoted) = rest
            .split_once("): \"")
            .filter(|(id, _)| id.bytes().all(|b| b.is_ascii_digit()))
            .map(|(_, after)| after)
        else {
            continue;
        };
        if let Some((path, _)) = quoted.split_once('"') {
            paths.push(path.to_string());
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{get, post};

    #[test]
    fn route_paths_lists_every_declared_path() {
        let router: Router<AppState> = Router::new().route("/api/x/a/one", get(|| async {})).route(
            "/api/x/a/two/{id}",
            get(|| async {}).merge(post(|| async {})),
        );
        let mut paths = route_paths(&router);
        paths.sort();
        assert_eq!(paths, ["/api/x/a/one", "/api/x/a/two/{id}"]);
        assert!(route_paths(&Router::new()).is_empty());
        let root: Router<AppState> = Router::new().route("/", get(|| async {}));
        assert_eq!(route_paths(&root), ["/"]);
        let root: Router<AppState> = Router::new().route("/", get(|| async {}));
        assert_eq!(route_paths(&root), ["/"]);
    }

    struct Named(Option<&'static str>);
    impl Extension for Named {
        fn name(&self) -> &'static str {
            "named"
        }
        fn product_name(&self) -> Option<&'static str> {
            self.0
        }
    }

    #[test]
    fn the_product_name_is_the_first_extension_that_gives_one() {
        assert_eq!(product_name(&[]), "Net Lantern");
        let none: Arc<dyn Extension> = Arc::new(Named(None));
        let pro: Arc<dyn Extension> = Arc::new(Named(Some("Net Lantern Pro")));
        let other: Arc<dyn Extension> = Arc::new(Named(Some("Other")));
        assert_eq!(product_name(&[Arc::clone(&none)]), "Net Lantern");
        assert_eq!(product_name(&[none, pro, other]), "Net Lantern Pro");
    }

    #[test]
    fn names_are_simple_lowercase_identifiers() {
        for ok in ["pro", "office2", "a_b"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in ["", "Pro", "2pro", "a/b", "a-b", "a b", ".."] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}
