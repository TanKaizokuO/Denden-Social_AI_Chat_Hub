//! The fixed list of sites, and the rules for where a link may open.
//! To add a site, add one entry to `SITES`. Nothing else changes.

use gtk4::glib::{Uri, UriFlags};

#[derive(Debug)]
pub struct Site {
    pub id: &'static str,
    pub name: &'static str,
    pub home: &'static str,
    /// Domains that belong to the site. Subdomains count too.
    pub domains: &'static [&'static str],
    /// Exact hosts of login providers this site hands over to.
    pub login_hosts: &'static [&'static str],
    /// Whether the start screen suggests notifications.
    pub suggest_notify: bool,
    /// Built on this computer: no login, so no accounts and no notifications.
    pub local: bool,
}

const GOOGLE: &str = "accounts.google.com";
const GOOGLE_IN: &str = "accounts.google.co.in";
const YOUTUBE: &str = "accounts.youtube.com"; // Google's login passes through it
const APPLE: &str = "appleid.apple.com";
const APPLE_NEW: &str = "account.apple.com";

pub static SITES: &[Site] = &[
    Site {
        id: "whatsapp",
        name: "WhatsApp",
        home: "https://web.whatsapp.com/",
        domains: &["web.whatsapp.com"],
        login_hosts: &[],
        suggest_notify: true,
        local: false,
    },
    Site {
        id: "instagram",
        name: "Instagram",
        home: "https://www.instagram.com/",
        domains: &["instagram.com"],
        login_hosts: &["www.facebook.com", "m.facebook.com", "facebook.com"],
        suggest_notify: false,
        local: false,
    },
    Site {
        id: "linkedin",
        name: "LinkedIn",
        home: "https://www.linkedin.com/feed/",
        domains: &["linkedin.com"],
        login_hosts: &[
            GOOGLE, GOOGLE_IN, YOUTUBE, APPLE, APPLE_NEW,
            "login.live.com", "login.microsoftonline.com",
        ],
        suggest_notify: false,
        local: false,
    },
    Site {
        id: "x",
        name: "X",
        home: "https://x.com/home",
        domains: &["x.com", "twitter.com"],
        login_hosts: &[GOOGLE, GOOGLE_IN, YOUTUBE, APPLE, APPLE_NEW],
        suggest_notify: false,
        local: false,
    },
    Site {
        id: "claude",
        name: "Claude",
        home: "https://claude.ai/new",
        domains: &["claude.ai"],
        login_hosts: &[GOOGLE, GOOGLE_IN, YOUTUBE, APPLE, APPLE_NEW],
        suggest_notify: false,
        local: false,
    },
    Site {
        id: "gemini",
        name: "Gemini",
        home: "https://gemini.google.com/app",
        domains: &["gemini.google.com"],
        login_hosts: &[GOOGLE, GOOGLE_IN, YOUTUBE],
        suggest_notify: false,
        local: false,
    },
    Site {
        id: "ledger",
        name: "Token Ledger",
        home: "token-ledger://page/",
        domains: &[],
        login_hosts: &[],
        suggest_notify: false,
        local: true,
    },
];

/// The scheme of `ledger`'s address. Only its own tab is ever served.
pub const LEDGER_SCHEME: &str = "token-ledger";

/// Where a URL should open.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Dest {
    /// In the tab it came from.
    Here,
    /// In the tab it came from, because it is that site's login provider.
    Login,
    /// In the tab of another of our sites (index into `SITES`).
    Tab(usize),
    /// In the default browser.
    Browser,
    /// Nowhere.
    Blocked,
}

pub fn classify(from: &Site, url: &str) -> Dest {
    // Chromium-style "about:blank" popups start with an empty address.
    if url.is_empty() {
        return Dest::Here;
    }
    if from.local && url.starts_with(from.home) {
        return Dest::Here;
    }
    let Ok(uri) = Uri::parse(url, UriFlags::PARSE_RELAXED | UriFlags::ENCODED) else {
        return Dest::Blocked;
    };
    match uri.scheme().to_ascii_lowercase().as_str() {
        "http" | "https" => {}
        "about" | "blob" | "data" => return Dest::Here,
        "mailto" | "tel" => return Dest::Browser,
        _ => return Dest::Blocked,
    }
    let host = uri.host().map(|h| h.to_ascii_lowercase()).unwrap_or_default();
    let path = uri.path().to_string();

    if host.is_empty() {
        Dest::Blocked
    } else if leaves_site(&host, &path) {
        Dest::Browser
    } else if owns(from, &host) {
        Dest::Here
    } else if from.login_hosts.contains(&host.as_str())
        && (!host.ends_with("facebook.com") || is_facebook_login(&path))
    {
        Dest::Login
    } else if let Some(i) = SITES.iter().position(|s| owns(s, &host)) {
        Dest::Tab(i)
    } else {
        Dest::Browser
    }
}

fn owns(site: &Site, host: &str) -> bool {
    site.domains.iter().any(|d| {
        host == *d || host.strip_suffix(d).is_some_and(|rest| rest.ends_with('.'))
    })
}

/// Addresses on our sites that only forward to an outside website.
fn leaves_site(host: &str, path: &str) -> bool {
    host == "l.instagram.com"
        || (host.ends_with("linkedin.com")
            && (path.starts_with("/redir/") || path.starts_with("/safety/go")))
}

/// Facebook is allowed inside the app only as Instagram's login page.
fn is_facebook_login(path: &str) -> bool {
    // OAuth pages may carry an API version first: /v19.0/dialog/oauth
    let path = match path.strip_prefix("/v").and_then(|p| p.split_once('/')) {
        Some((v, _)) if v.starts_with(|c: char| c.is_ascii_digit()) => &path[v.len() + 2..],
        _ => path,
    };
    ["/login", "/dialog/", "/oidc/", "/oauth", "/checkpoint", "/two_factor",
     "/two_step_verification", "/recover", "/privacy/consent"]
        .iter()
        .any(|p| path.starts_with(p))
}

const GEMINI: &str = "https://gemini.google.com/";

/// Whether `rest` of an address starts with Gemini's own page, not "apple".
fn is_gemini_app(rest: &str) -> bool {
    rest.strip_prefix("app").is_some_and(|r| r.is_empty() || r.starts_with(['/', '?', '#']))
}

/// Google numbers the accounts signed in to one profile. Gemini has the number
/// in its address: /u/1/app is the second one, and plain /app the first.
/// `None` when the address does not tell.
pub fn google_user(url: &str) -> Option<u32> {
    let rest = url.strip_prefix(GEMINI)?;
    match rest.strip_prefix("u/") {
        Some(r) => r.split(['/', '?', '#']).next()?.parse().ok().filter(|n| *n < 100),
        None => is_gemini_app(rest).then_some(0),
    }
}

/// The same address for that Google account, if it does not name one itself.
pub fn for_google_user(url: &str, user: u32) -> String {
    match url.strip_prefix(GEMINI) {
        Some(rest) if user > 0 && is_gemini_app(rest) => format!("{GEMINI}u/{user}/{rest}"),
        _ => url.into(),
    }
}

/// Unread count from a page title: "(3) WhatsApp" is 3, "(99+) Feed" is 99.
pub fn unread(title: &str) -> u32 {
    title
        .trim_start()
        .strip_prefix('(')
        .and_then(|t| t.split_once(')'))
        .and_then(|(n, _)| n.trim_end_matches('+').parse().ok())
        .unwrap_or(0)
}

/// A safe file name for a download: no folders, never empty or hidden.
pub fn safe_name(suggested: &str) -> String {
    let clean: String = suggested
        .chars()
        .map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c })
        .collect();
    let clean = clean.trim().trim_start_matches('.');
    if clean.is_empty() { "download".into() } else { clean.into() }
}

/// "photo.jpg" becomes "photo (1).jpg", then "photo (2).jpg", until free.
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.into();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (1..).map(|n| format!("{stem} ({n}){ext}")).find(|n| !taken(n)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index_of(id: &str) -> Option<usize> {
        SITES.iter().position(|s| s.id == id)
    }

    fn go(from: &str, url: &str) -> Dest {
        classify(&SITES[index_of(from).unwrap()], url)
    }

    #[test]
    fn every_home_page_stays_in_its_own_tab() {
        for s in SITES {
            assert_eq!(classify(s, s.home), Dest::Here, "{}", s.id);
        }
    }

    #[test]
    fn outside_links_go_to_the_browser() {
        assert_eq!(go("whatsapp", "https://example.com/news"), Dest::Browser);
        assert_eq!(go("whatsapp", "https://www.facebook.com/login"), Dest::Browser);
        assert_eq!(go("x", "https://t.co/abc"), Dest::Browser);
        assert_eq!(go("instagram", "https://l.instagram.com/?u=https%3A%2F%2Fa.com"), Dest::Browser);
        assert_eq!(go("linkedin", "https://www.linkedin.com/redir/redirect?url=a"), Dest::Browser);
        assert_eq!(go("linkedin", "https://www.linkedin.com/safety/go?url=a"), Dest::Browser);
        assert_eq!(go("linkedin", "mailto:a@example.com"), Dest::Browser);
    }

    #[test]
    fn lookalike_domains_are_outside() {
        for url in [
            "https://web.whatsapp.com.evil.com/",
            "https://evilinstagram.com/",
            "https://accounts.google.com.evil.com/",
            "https://notx.com/",
            "https://x.com@evil.com/",
        ] {
            assert_eq!(go("x", url), Dest::Browser, "{url}");
        }
    }

    #[test]
    fn links_to_our_other_sites_switch_tab() {
        let ig = index_of("instagram").unwrap();
        assert_eq!(go("whatsapp", "https://www.instagram.com/reel/1/"), Dest::Tab(ig));
        assert_eq!(go("linkedin", "https://twitter.com/a"), Dest::Tab(index_of("x").unwrap()));
    }

    #[test]
    fn login_providers_open_inside() {
        assert_eq!(go("x", "https://accounts.google.com/gsi/select"), Dest::Login);
        assert_eq!(go("linkedin", "https://appleid.apple.com/auth/authorize"), Dest::Login);
        assert_eq!(go("instagram", "https://www.facebook.com/v19.0/dialog/oauth?x=1"), Dest::Login);
        assert_eq!(go("instagram", "https://www.facebook.com/login.php"), Dest::Login);
        assert_eq!(go("instagram", "https://www.facebook.com/some.page"), Dest::Browser);
        assert_eq!(go("whatsapp", "https://accounts.google.com/"), Dest::Browser);
        assert_eq!(go("claude", "https://accounts.google.com/o/oauth2/v2/auth"), Dest::Login);
        assert_eq!(go("gemini", "https://accounts.google.com/ServiceLogin"), Dest::Login);
        assert_eq!(go("gemini", "https://www.google.com/search?q=a"), Dest::Browser);
        assert_eq!(go("ledger", "https://claude.ai/new"), Dest::Tab(index_of("claude").unwrap()));
    }

    #[test]
    fn odd_schemes_are_blocked() {
        assert_eq!(go("x", "file:///etc/passwd"), Dest::Blocked);
        assert_eq!(go("x", "intent://foo"), Dest::Blocked);
        assert_eq!(go("claude", "token-ledger://page/"), Dest::Blocked);
        assert_eq!(go("whatsapp", "blob:https://web.whatsapp.com/1-2"), Dest::Here);
        assert_eq!(go("x", "about:blank"), Dest::Here);
        assert_eq!(go("x", ""), Dest::Here);
    }

    #[test]
    fn gemini_keeps_its_google_account() {
        assert_eq!(google_user("https://gemini.google.com/u/1/app?pli=1"), Some(1));
        assert_eq!(google_user("https://gemini.google.com/u/2/app/abc"), Some(2));
        assert_eq!(google_user("https://gemini.google.com/app/abc"), Some(0));
        for unclear in [
            "https://gemini.google.com/share/abc",
            "https://gemini.google.com/apple",
            "https://gemini.google.com/u/x/app",
            "https://accounts.google.com/u/1/app",
            "https://claude.ai/new",
            "",
        ] {
            assert_eq!(google_user(unclear), None, "{unclear}");
        }

        let home = SITES[index_of("gemini").unwrap()].home;
        assert_eq!(for_google_user(home, 0), home);
        assert_eq!(for_google_user(home, 1), "https://gemini.google.com/u/1/app");
        assert_eq!(for_google_user("https://gemini.google.com/app/abc", 1), "https://gemini.google.com/u/1/app/abc");
        for same in ["https://gemini.google.com/u/0/app", "https://gemini.google.com/share/a", "https://claude.ai/new"] {
            assert_eq!(for_google_user(same, 1), same);
        }
    }

    #[test]
    fn unread_counts() {
        assert_eq!(unread("(3) WhatsApp"), 3);
        assert_eq!(unread("(99+) Feed | LinkedIn"), 99);
        assert_eq!(unread("WhatsApp"), 0);
        assert_eq!(unread("(new) Home / X"), 0);
        assert_eq!(unread(""), 0);
    }

    #[test]
    fn download_names() {
        assert_eq!(safe_name("../../.bashrc"), "_.._.bashrc");
        assert_eq!(safe_name(".."), "download");
        assert_eq!(safe_name(".bashrc"), "bashrc");
        let taken = |n: &str| ["a.jpg", "a (1).jpg", "notes"].contains(&n);
        assert_eq!(free_name("a.jpg", taken), "a (2).jpg");
        assert_eq!(free_name("notes", taken), "notes (1)");
        assert_eq!(free_name("b.jpg", taken), "b.jpg");
    }
}
