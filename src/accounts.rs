//! Accounts: each one is a tab with its own name, login and notification choice.

use crate::sites::{SITES, Site};

#[derive(Debug, Clone)]
pub struct Account {
    /// The site's id for its first account; "whatsapp-2" and so on for the rest.
    pub id: String,
    pub site: &'static Site,
    /// What the user calls it: "Personal", "Business". May be empty.
    pub name: String,
    /// Whether it has a tab.
    pub open: bool,
    pub notify: bool,
}

impl Account {
    pub fn first(site: &'static Site) -> Self {
        Self { id: site.id.into(), site, name: String::new(), open: true, notify: site.suggest_notify }
    }

    /// `number` must never have been used before, or the new account would
    /// find the login of a removed one.
    pub fn extra(site: &'static Site, number: u32) -> Self {
        Self { id: format!("{}-{number}", site.id), ..Self::first(site) }
    }

    /// The first account of each site shares one profile, so that signing in
    /// with Google works across sites. Every other account has its own.
    pub fn is_extra(&self) -> bool {
        self.id != self.site.id
    }

    pub fn label(&self) -> String {
        if self.name.is_empty() { self.site.name.into() } else { format!("{} {}", self.site.name, self.name) }
    }
}

/// The site an account id belongs to, if the id is well formed.
pub fn site_of(id: &str) -> Option<&'static Site> {
    SITES.iter().find(|s| {
        id == s.id
            || id
                .strip_prefix(s.id)
                .and_then(|r| r.strip_prefix('-'))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Trims names and gives accounts that would look the same a number.
pub fn tidy(accounts: &mut [Account]) {
    for i in 0..accounts.len() {
        accounts[i].name = accounts[i].name.split_whitespace().collect::<Vec<_>>().join(" ");
        let taken = |name: &str, list: &[Account]| {
            list[..i].iter().any(|a| a.site.id == list[i].site.id && a.name.eq_ignore_ascii_case(name))
        };
        if taken(&accounts[i].name, accounts) {
            let base = accounts[i].name.clone();
            let free = (2..)
                .map(|n| format!("{base} {n}").trim().to_string())
                .find(|name| !taken(name, accounts));
            accounts[i].name = free.unwrap_or(base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[&str]) -> Vec<String> {
        let mut list: Vec<_> = names
            .iter()
            .map(|n| Account { name: (*n).into(), ..Account::first(&SITES[0]) })
            .collect();
        tidy(&mut list);
        list.iter().map(Account::label).collect()
    }

    #[test]
    fn labels() {
        assert_eq!(named(&["Personal", "Business"]), ["WhatsApp Personal", "WhatsApp Business"]);
        assert_eq!(named(&[""]), ["WhatsApp"]);
        assert_eq!(named(&["", "", ""]), ["WhatsApp", "WhatsApp 2", "WhatsApp 3"]);
        assert_eq!(named(&["  My   work ", "my work"]), ["WhatsApp My work", "WhatsApp my work 2"]);
    }

    #[test]
    fn ids() {
        assert_eq!(site_of("whatsapp").unwrap().id, "whatsapp");
        assert_eq!(site_of("x-12").unwrap().id, "x");
        assert_eq!(Account::extra(&SITES[1], 3).id, "instagram-3");
        assert!(Account::extra(&SITES[1], 3).is_extra());
        for bad in ["", "x-", "x-1/../..", "xy", "reddit", "../x"] {
            assert!(site_of(bad).is_none(), "{bad}");
        }
    }
}
