%global app_id io.github.TanKaizokuO.Denden
%global debug_package %{nil}
%global repo Denden-Social_AI_Chat_Hub

Name:           denden
Version:        0.1.4
Release:        1%{?dist}
Summary:        WhatsApp, Instagram, LinkedIn, X, Claude and Gemini as tabs in one window
License:        PolyForm-Noncommercial-1.0.0
URL:            https://github.com/TanKaizokuO/%{repo}
Source0:        %{url}/archive/refs/tags/v%{version}.tar.gz#/%{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  gcc
BuildRequires:  pkgconfig(gtk4)
BuildRequires:  pkgconfig(webkitgtk-6.0)
Requires:       hicolor-icon-theme
Recommends:     gstreamer1-plugins-good

%description
Denden keeps chat and social websites as tabs in one window. Every account has
its own name, login, unread count and notification choice.

%prep
%autosetup -n %{repo}-%{version}

%build
cargo build --release --locked

%check
cargo test --release --locked

%install
scripts/stage.sh %{buildroot}

%files
%license LICENSE
%doc README.md
%{_bindir}/denden
%{_datadir}/applications/%{app_id}.desktop
%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
%{_datadir}/metainfo/%{app_id}.metainfo.xml
