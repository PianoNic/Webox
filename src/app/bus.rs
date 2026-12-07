//! The action bus and the state keys (docs/theming-engine.md, "Behaviour and coherence" §3).
//!
//! Every change the UI makes to app state goes through one entry point, [`App::dispatch`], whatever started it: a shortcut, a
//! built-in button, later a plugin (`ui.dispatch`) or a theme's widget. Each action has a stable string id ("space.open") and
//! the same guards for every caller, so a button a layout moves elsewhere, or a plugin's button, behaves exactly like the
//! built-in one. A refused action shows the same toast as the built-in path.
//!
//! State keys are the read-only, typed view of app state that layout conditions and theme bindings use ("nav.page",
//! "space.selected", "call.active", ...). [`StateBits`] packs the ones layouts switch on into one `u64` per frame, so a
//! layout re-solves only when a bit changes. The id lists are published in docs/plugins.md and stay unstable until the
//! theme packages ship (theming engine phase 7).
use crate::*;

/// Who dispatched an action: for logs and for rules such as "themes act only on a user gesture".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)] // Theme: dispatch from theme packages' widgets (theming phase 8)
pub(crate) enum Origin { Shortcut, Ui, Plugin, Theme }

/// Why an action was refused; shown as a toast and answered to plugins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Refusal(pub(crate) String);

/// Where a theme's widget opened the pinned messages, the space settings menu and a composer tool (egui temp data).
pub(crate) const PINS_ANCHOR: &str = "pins-anchor";
pub(crate) const GEAR_ANCHOR: &str = "gear-anchor";
pub(crate) const TOOL_ANCHOR: &str = "composer-tool-anchor";
/// The composer tool asked for and not yet run.
pub(crate) const TOOL_PENDING: &str = "composer-tool";

/// Panels a layout can open and close (`panel.toggle`): the space list, the profile panel beside a 1:1 conversation
/// (`conversation` variant `profile_panel: side`) and the member list beside a group space (`member_list: side`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Panel { List, Profile, Members }

#[allow(dead_code)]
impl Panel {
    pub(crate) fn id(self) -> &'static str { match self { Panel::List => "list", Panel::Profile => "profile", Panel::Members => "members" } }
    pub(crate) fn parse(s: &str) -> Option<Panel> {
        match s { "list" => Some(Panel::List), "profile" => Some(Panel::Profile), "members" => Some(Panel::Members), _ => None }
    }
}

/// The setting that remembers whether a side panel is open (the space list's own state is not saved).
fn panel_setting(p: Panel) -> Option<&'static str> {
    match p { Panel::Profile => Some("profile_panel"), Panel::Members => Some("member_list"), Panel::List => None }
}
/// Whether the side panel `p` is open in `settings`: closed until first opened.
pub(crate) fn panel_open(settings: &serde_json::Value, p: Panel) -> bool { panel_setting(p).is_some_and(|k| settings[k].as_bool().unwrap_or(false)) }
/// Opens a closed side panel and closes an open one, in `settings`.
pub(crate) fn toggle_panel(settings: &mut serde_json::Value, p: Panel) {
    if let Some(k) = panel_setting(p) { settings[k] = serde_json::json!(!panel_open(settings, p)); }
}

fn tab_id(t: Tab) -> &'static str {
    match t {
        Tab::Messaging => "messaging", Tab::Meetings => "meetings", Tab::Calling => "calls", Tab::Whiteboards => "whiteboards",
        Tab::Contacts => "contacts", Tab::Teams => "teams", Tab::Voicemail => "voicemail", Tab::Settings => "settings",
    }
}
fn tab_parse(s: &str) -> Option<Tab> {
    Some(match s {
        "messaging" => Tab::Messaging, "meetings" => Tab::Meetings, "calls" => Tab::Calling, "whiteboards" => Tab::Whiteboards,
        "contacts" => Tab::Contacts, "teams" => Tab::Teams, "voicemail" => Tab::Voicemail, "settings" => Tab::Settings, _ => return None,
    })
}

/// The tools `composer.tool` opens or runs.
pub(crate) const COMPOSER_TOOLS: [&str; 8] = ["attach", "screenshot", "emoji", "gif", "mention", "markdown", "later", "more"];

/// The id of a conversation tab (`conv.tab`); a 1:1 conversation's profile and a group space's people are both `people`.
pub(crate) fn conv_tab_id(t: ConvTab) -> &'static str {
    match t { ConvTab::Messages => "messages", ConvTab::Profile | ConvTab::People => "people", ConvTab::Content => "content", ConvTab::Meetings => "meetings", ConvTab::Apps => "apps" }
}

impl Act {
    /// The action's stable id (docs/plugins.md, "Actions").
    pub(crate) fn id(&self) -> &'static str {
        match self {
            Act::Tab(_) => "nav.page", Act::Back => "nav.back", Act::Forward => "nav.forward", Act::Prev => "nav.prev_space",
            Act::Next => "nav.next_space", Act::Search => "search.open", Act::Prefs => "settings.open", Act::Shortcuts => "shortcuts.toggle",
            Act::CreateSpace => "space.new", Act::NewMessage => "message.new", Act::Contact => "contacts.open", Act::Quit => "app.quit", Act::ZoomIn => "app.zoom_in",
            Act::ZoomOut => "app.zoom_out", Act::List(_) => "list.tab", Act::Filter(_) => "list.filter", Act::Favorite => "space.favorite_toggle",
            Act::ToggleRail => "ui.rail_wide", Act::AddPeople => "space.add_people", Act::LeaveSpace => "space.leave", Act::Reload => "space.reload",
            Act::CopyInfo => "space.copy_info", Act::Composer(_) => "composer.command", Act::SpaceOpen(_) => "space.open",
            Act::SpaceFavorite(..) => "space.favorite", Act::CallStart { .. } => "call.start", Act::CallHangUp => "call.hang_up",
            Act::CallMute => "call.mute", Act::CallVideo => "call.video", Act::VoiceMute => "voice.mute", Act::VoiceDeafen => "voice.deafen", Act::PanelToggle(_) => "panel.toggle",
            Act::MenuStatus => "menu.status", Act::MenuAudio(_) => "menu.audio", Act::SpaceMenu(_) => "menu.space", Act::ProfileOpen(_) => "profile.open",
            Act::OpenDirect(_) => "space.open_direct", Act::CallJoin(_) => "call.join", Act::SettingsAt(_) => "settings.open",
            Act::ConvTab(_) => "conv.tab", Act::SpacePins(_) => "space.pins", Act::SpaceFind(_) => "space.find",
            Act::SpaceSettingsMenu(_) => "menu.space_settings", Act::CallIn { .. } => "call.start_in", Act::ComposerTool(_) => "composer.tool",
            Act::CallShare => "call.share", Act::CallPopout => "call.popout",
        }
    }

    /// Builds an action from its id and JSON arguments (plugins, theme widgets). `None` for an unknown id or missing arguments.
    pub(crate) fn parse(id: &str, args: &serde_json::Value) -> Option<Act> {
        let s = |k: &str| args.get(k).and_then(|v| v.as_str());
        let b = |k: &str| args.get(k).and_then(|v| v.as_bool());
        Some(match id {
            "nav.page" => Act::Tab(tab_parse(s("page")?)?),
            "nav.back" => Act::Back, "nav.forward" => Act::Forward, "nav.prev_space" => Act::Prev, "nav.next_space" => Act::Next,
            "search.open" => Act::Search,
            "settings.open" => match s("page") {
                None => Act::Prefs,
                Some(p) => Act::SettingsAt(crate::ui::settings::nav::NAV.iter().map(|n| n.0).find(|x| format!("{x:?}").eq_ignore_ascii_case(p))?),
            }, "shortcuts.toggle" => Act::Shortcuts, "space.new" => Act::CreateSpace, "message.new" => Act::NewMessage,
            "contacts.open" => Act::Contact, "app.zoom_in" => Act::ZoomIn, "app.zoom_out" => Act::ZoomOut,
            "list.tab" => Act::List(match s("tab")? { "all" => ListTab::All, "direct" => ListTab::Direct, "spaces" => ListTab::Spaces, "public" => ListTab::Public, _ => return None }),
            "space.favorite_toggle" => Act::Favorite, "ui.rail_wide" => Act::ToggleRail, "space.add_people" => Act::AddPeople,
            "space.leave" => Act::LeaveSpace, "space.reload" => Act::Reload, "space.copy_info" => Act::CopyInfo,
            "space.open" => Act::SpaceOpen(s("space")?.to_string()),
            "space.favorite" => Act::SpaceFavorite(s("space")?.to_string(), b("on")?),
            "call.start" => Act::CallStart { email: s("email")?.to_string(), name: s("name").unwrap_or_default().to_string(), video: b("video").unwrap_or(false) },
            "call.hang_up" => Act::CallHangUp, "call.mute" => Act::CallMute, "call.video" => Act::CallVideo,
            "voice.mute" => Act::VoiceMute, "voice.deafen" => Act::VoiceDeafen,
            "call.share" => Act::CallShare, "call.popout" => Act::CallPopout,
            "panel.toggle" => Act::PanelToggle(Panel::parse(s("panel")?)?),
            "menu.status" => Act::MenuStatus, "menu.space" => Act::SpaceMenu(s("space")?.to_string()),
            "menu.audio" => Act::MenuAudio(match s("side")? { "input" => true, "output" => false, _ => return None }),
            "profile.open" => Act::ProfileOpen(s("person")?.to_string()), "space.open_direct" => Act::OpenDirect(s("person")?.to_string()),
            "call.join" => Act::CallJoin(s("space")?.to_string()),
            "conv.tab" => Act::ConvTab(match s("tab")? {
                "messages" => ConvTab::Messages, "people" => ConvTab::People, "content" => ConvTab::Content,
                "meetings" => ConvTab::Meetings, "apps" => ConvTab::Apps, _ => return None,
            }),
            "space.pins" => Act::SpacePins(s("space")?.to_string()), "space.find" => Act::SpaceFind(s("space")?.to_string()),
            "menu.space_settings" => Act::SpaceSettingsMenu(s("space")?.to_string()),
            "call.start_in" => Act::CallIn { space: s("space")?.to_string(), video: b("video").unwrap_or(false) },
            "composer.tool" => Act::ComposerTool(COMPOSER_TOOLS.iter().find(|x| Some(**x) == s("tool")).copied()?),
            // app.quit, list.filter and composer.command stay built-in: quitting and formatting are the user's own keys.
            _ => return None,
        })
    }
}

/// What a call control action presses: the same `CallActions` as the call window's button (hang up, mute, video).
pub(crate) fn call_control(a: &Act) -> Option<crate::ui::call::CallActions> {
    use crate::ui::call::CallActions as C;
    match a {
        Act::CallHangUp => Some(C { hang: true, ..Default::default() }),
        Act::CallMute => Some(C { mute: true, ..Default::default() }),
        Act::CallVideo => Some(C { video: true, ..Default::default() }),
        _ => None,
    }
}

/// The actions a theme's widgets may use (docs/data-api.md §5.2): the id, and the write tier it needs (None = free:
/// navigation and the window's own state). Anything else, such as leaving a space, stays with the built-in UI and its
/// confirmations.
pub(crate) fn theme_tier(id: &str) -> Option<(&'static str, Option<&'static str>)> {
    const FREE: [&str; 27] = ["menu.audio", "nav.page", "nav.back", "nav.forward", "nav.prev_space", "nav.next_space", "search.open", "settings.open",
        "shortcuts.toggle", "space.new", "contacts.open", "space.open", "list.tab", "ui.rail_wide", "panel.toggle", "space.copy_info",
        "menu.status", "menu.space", "profile.open", "space.open_direct", "conv.tab", "space.pins", "space.find", "menu.space_settings",
        "composer.tool", "call.popout", "message.new"];
    const WRITE: [(&str, &str); 10] = [("voice.mute", "write.calls"), ("voice.deafen", "write.calls"), ("space.favorite", "write.spaces"), ("space.favorite_toggle", "write.spaces"), ("call.hang_up", "write.calls"),
        ("call.mute", "write.calls"), ("call.video", "write.calls"), ("call.join", "write.calls"), ("call.start_in", "write.calls"), ("call.share", "write.calls")];
    FREE.iter().find(|x| **x == id).map(|x| (*x, None)).or_else(|| WRITE.iter().find(|x| x.0 == id).map(|x| (x.0, Some(x.1))))
}

#[allow(dead_code)] // state() and state_bits() serve the layout engine (theming phase 4) and theme bindings
impl App {
    fn call_active(&self) -> bool { self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none()) }
    /// Whether the profile panel beside a 1:1 conversation is open (a setting; closed until first opened).
    pub(crate) fn profile_panel_open(&self) -> bool { panel_open(&self.settings, Panel::Profile) }
    /// Whether the member list beside a group space is open (a setting; closed until first opened).
    pub(crate) fn member_list_open(&self) -> bool { panel_open(&self.settings, Panel::Members) }

    /// The one way UI changes app state. Checks the same guards for every caller and shows a refusal as a toast.
    pub(crate) fn dispatch(&mut self, a: Act, origin: Origin, ctx: &egui::Context) -> Result<(), Refusal> {
        let r = self.guard(&a);
        if let Err(Refusal(why)) = &r {
            let now = ctx.input(|i| i.time);
            if !why.is_empty() { self.toast(why.clone(), now); }
            // A plugin's refused action also goes to the plugin log, by its id, so its author can see why.
            if origin == Origin::Plugin { self.plugin_log.push(format!("ui.dispatch {} refused: {}", a.id(), if why.is_empty() { "nothing to act on" } else { why })); }
            return r;
        }
        // Ctrl+F with Discord's search (`search: side`): the open chat's search box (a theme's "Find or start a conversation"
        // keeps the search popup).
        if origin == Origin::Shortcut && matches!(a, Act::Search) && self.chat_search_side() && self.tab == Tab::Messaging && self.selected.is_some() {
            crate::ui::chat_search::focus(ctx);
            return Ok(());
        }
        self.run(a, ctx);
        Ok(())
    }

    /// The guards of an action: what must hold before it runs.
    fn guard(&self, a: &Act) -> Result<(), Refusal> {
        let no = |s: &str| Err(Refusal(tr(s).to_string()));
        match a {
            Act::SpaceOpen(id) | Act::SpaceFavorite(id, _) | Act::CallJoin(id) | Act::SpaceMenu(id) | Act::SpacePins(id) | Act::SpaceFind(id)
                | Act::SpaceSettingsMenu(id) | Act::CallIn { space: id, .. } if !self.spaces.iter().any(|s| &s.id == id) => no("This space is not available."),
            // Nothing open: nothing to act on, and nothing to say.
            Act::ConvTab(_) | Act::ComposerTool(_) if self.selected.is_none() => Err(Refusal(String::new())),
            Act::ProfileOpen(id) | Act::OpenDirect(id) if self.person_by_id(id).is_none() => no("This person is not available."),
            Act::CallStart { email, .. } => {
                if self.call_active() { return no("A call is already in progress."); }
                if let Err(e) = cloud::locus::call_allowed(email, std::env::var(cloud::locus::GUARD_ENV).ok().as_deref()) { return Err(Refusal(e)); }
                if self.client.is_none() { return no("Not connected"); }
                Ok(())
            }
            // No call: nothing to do, and nothing to say.
            Act::CallHangUp | Act::CallMute | Act::CallVideo | Act::CallShare | Act::CallPopout if !self.call_active() => Err(Refusal(String::new())),
            _ => Ok(()),
        }
    }

    /// Runs an action whose guards passed.
    fn run(&mut self, a: Act, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        match a {
            Act::SpaceOpen(id) => self.open_space(id),
            Act::SpaceFavorite(id, on) => self.set_favorite(&id, on),
            Act::CallStart { email, name, video } => self.start_call_with(&email, &name, now, video),
            // The call controls do what the call window's buttons do, on the same path (`finish_call_actions`: the offline sample
            // acts on its made-up call only), wherever the button sits: the call window, the inline stage, a theme's panel.
            Act::CallHangUp | Act::CallMute | Act::CallVideo => if let Some(c) = call_control(&a) { self.finish_call_actions(ctx, c, "") },
            Act::VoiceMute => self.toggle_mic_mute(),
            Act::VoiceDeafen => self.toggle_deafen(),
            Act::CallShare => self.call_share_pressed(now),
            Act::CallPopout => self.call_popout(),
            Act::PanelToggle(Panel::List) => self.list_hidden = !self.list_hidden,
            // Kept across conversations and restarts, as chat apps keep their profile panel.
            // The member list is kept across spaces and restarts too, as Discord keeps it.
            Act::PanelToggle(p @ (Panel::Profile | Panel::Members)) => {
                toggle_panel(&mut self.settings, p);
                crate::platform::system::save_settings(&self.cfg, &self.settings);
            }
            Act::MenuStatus => {
                // The status menu opens at the widget that asked (Night Chat's self panel), else at the header's avatar; asked
                // again while open, it closes (profile_menu::status_menu_toggle).
                let at = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("view-anchor")));
                crate::ui::profile_menu::status_menu_toggle(ctx, at)
            }
            Act::ConvTab(tab) => {
                // A direct conversation's people tab is its profile; a tab clicked again shows the messages (like a side panel).
                let direct = self.selected.as_deref().and_then(|id| self.spaces.iter().find(|s| s.id == id)).is_some_and(|s| s.direct);
                let tab = match tab { ConvTab::People | ConvTab::Profile => if direct { ConvTab::Profile } else { ConvTab::People }, t => t };
                self.conv_tab = if self.conv_tab == tab { ConvTab::Messages } else { tab };
            }
            Act::SpacePins(id) => {
                if let Some(at) = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("view-anchor"))) { ctx.data_mut(|d| d.insert_temp(egui::Id::new(PINS_ANCHOR), at)); }
                self.conv_tab = ConvTab::Messages;
                crate::ui::space_tabs::pins_toggle(ctx, &id);
            }
            Act::SpaceFind(id) => self.find_in_space(ctx, &id),
            Act::MenuAudio(input) => Self::audio_menu_toggle(ctx, input, ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("view-anchor")))),
            Act::SpaceSettingsMenu(_) => {
                if let Some(at) = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("view-anchor"))) { ctx.data_mut(|d| d.insert_temp(egui::Id::new(GEAR_ANCHOR), at)); }
                crate::ui::menu::menu_toggle(ctx, "gear");
            }
            Act::CallIn { space, video } => if let Some(s) = self.spaces.iter().find(|s| s.id == space).cloned() {
                if !self.calls_offered(&s) { self.toast(crate::tr("Calling isn't available in this space."), now) }
                else if s.direct {
                    // The 1:1 call goes through `call.start` and its guards.
                    let peer = self.direct_person(&s).filter(|p| !p.email.is_empty()).map(|p| (p.email, p.name))
                        .or_else(|| s.participants.iter().find(|p| !p.email.is_empty() && !p.email.eq_ignore_ascii_case(&self.me.email)).map(|p| (p.email.clone(), p.name.clone())));
                    match peer {
                        // The call belongs to this conversation, whatever address the locus reports for the other side.
                        Some((email, name)) => {
                            self.call.dial_from = Some(s.id.clone());
                            let _ = self.dispatch(Act::CallStart { email, name, video }, Origin::Ui, ctx);
                            self.call.dial_from = None;
                        }
                        None => self.toast(crate::cloud::locus::call_allowed("", None).err().unwrap_or_default(), now),
                    }
                } else { self.join_space_meeting(&s, now) }
            },
            Act::ComposerTool(tool) => {
                // The composer runs it (it holds the draft and its state) and opens its pickers and menus at the widget.
                if let Some(at) = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("view-anchor"))) { ctx.data_mut(|d| d.insert_temp(egui::Id::new((TOOL_ANCHOR, tool)), at)); }
                ctx.data_mut(|d| d.insert_temp(egui::Id::new(TOOL_PENDING), tool));
            }
            Act::SpaceMenu(space) => {
                // At the widget that asked (a theme's button sets the anchor); a second click on the same row closes it.
                let at = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("view-anchor"))).unwrap_or(Rect::NOTHING);
                let key = egui::Id::new("row-menu-target");
                let same = ctx.data(|d| d.get_temp::<(String, Rect)>(key)).is_some_and(|(s, _)| s == space) && crate::ui::menu::menu_is_open(ctx, "row");
                if same { crate::ui::menu::menu_close(ctx, "row"); } else { ctx.data_mut(|d| d.insert_temp(key, (space, at))); crate::ui::menu::menu_open(ctx, "row"); }
            }
            Act::ProfileOpen(id) => if let Some(p) = self.person_by_id(&id) { Self::contact_card_open(ctx, &p) },
            Act::OpenDirect(id) => if let Some(p) = self.person_by_id(&id) { if !self.nav_open_chat(&p) { Self::contact_card_open(ctx, &p) } },
            Act::CallJoin(id) => if let Some(s) = self.spaces.iter().find(|s| s.id == id).cloned() { self.join_space_meeting(&s, now) },
            Act::SettingsAt(page) => { self.act_builtin(Act::Prefs, ctx); ctx.data_mut(|d| d.insert_temp(egui::Id::new("settings-goto"), page)); }
            other => self.act_builtin(other, ctx),
        }
    }

    /// A state key's current value (docs/plugins.md, "State keys"). `None` for an unknown key.
    pub(crate) fn state(&self, key: StateKey) -> StateVal<'_> {
        let sel = self.selected.as_deref().and_then(|id| self.spaces.iter().find(|s| s.id == id));
        match key {
            StateKey::NavPage => StateVal::Str(tab_id(self.tab)),
            StateKey::SpaceSelected => sel.map_or(StateVal::None, |s| StateVal::Str(&s.id)),
            StateKey::SpaceSelectedDirect => StateVal::Bool(sel.is_some_and(|s| s.direct)),
            StateKey::SpaceSelectedClosed => StateVal::Bool(sel.is_some_and(|s| s.closed)),
            StateKey::CallActive => StateVal::Bool(self.call_active()),
            StateKey::UiRailWide => StateVal::Bool(self.rail_wide),
            StateKey::UiListHidden => StateVal::Bool(self.list_hidden),
            StateKey::UiProfilePanel => StateVal::Bool(self.profile_panel_open()),
            StateKey::UiMemberList => StateVal::Bool(self.member_list_open()),
            StateKey::UnreadCount => StateVal::Num(self.spaces.iter().filter(|s| s.unread).count() as f64),
            StateKey::CallMuted => StateVal::Bool(self.call.muted),
            StateKey::VoiceDeafened => StateVal::Bool(self.voice().deafened),
            StateKey::NavCanBack => StateVal::Bool(self.hpos > 0),
            StateKey::NavCanForward => StateVal::Bool(self.hpos + 1 < self.history.len()),
            StateKey::CallState => self.call_state_id().map_or(StateVal::None, StateVal::Str),
            StateKey::CallSpace => self.call_space().map_or(StateVal::None, StateVal::Str),
            StateKey::CallName => self.call.cur.as_ref().map_or(StateVal::None, |c| StateVal::Str(&c.name)),
            StateKey::CallCamera => StateVal::Bool(self.call_active() && self.call.video.wanted),
            StateKey::CallSharing => StateVal::Bool(self.call_active() && (self.call.sharing || self.call.share_pending)),
        }
    }

    /// The layout-relevant state of this frame, packed (see [`StateBits`]). `width` is the window's content width in points.
    pub(crate) fn state_bits(&self, width: f32) -> StateBits {
        let sel = self.selected.as_deref().and_then(|id| self.spaces.iter().find(|s| s.id == id));
        let mut b = self.tab as u64 & 0xF;
        b |= (WidthClass::of(width) as u64) << 4;
        let flag = |on: bool, bit: u32| if on { 1u64 << bit } else { 0 };
        b |= flag(sel.is_some(), 8) | flag(sel.is_some_and(|s| s.direct), 9) | flag(sel.is_some_and(|s| s.closed), 10)
            | flag(self.call_active(), 11) | flag(self.rail_wide, 12) | flag(self.list_hidden, 13);
        StateBits(b)
    }
}

/// The state keys (docs/plugins.md, "State keys").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub(crate) enum StateKey { NavPage, SpaceSelected, SpaceSelectedDirect, SpaceSelectedClosed, CallActive, UiRailWide, UiListHidden, UnreadCount, CallMuted, NavCanBack, NavCanForward,
    /// The call's state (`call.state`): incoming, connecting, ringing, connected, reconnecting or ended; none without a call.
    CallState,
    /// The conversation the call belongs to (`call.space`), the call's name (`call.name`), our camera and our share on.
    CallSpace, CallName, CallCamera, CallSharing,
    /// The profile panel beside a 1:1 conversation is open (`ui.profile_panel`; `panel.toggle` with `profile`).
    UiProfilePanel,
    /// The speaker output is silenced and the microphone muted (`voice.deafened`; `voice.deafen`).
    VoiceDeafened,
    /// The member list beside a group space is open (`ui.member_list`; `panel.toggle` with `members`).
    UiMemberList }

#[allow(dead_code)]
impl StateKey {
    pub(crate) const ALL: [StateKey; 19] = [StateKey::VoiceDeafened, StateKey::NavPage, StateKey::SpaceSelected, StateKey::SpaceSelectedDirect, StateKey::SpaceSelectedClosed,
        StateKey::CallActive, StateKey::UiRailWide, StateKey::UiListHidden, StateKey::UnreadCount, StateKey::CallMuted, StateKey::NavCanBack, StateKey::NavCanForward,
        StateKey::CallState, StateKey::CallSpace, StateKey::CallName, StateKey::CallCamera, StateKey::CallSharing, StateKey::UiProfilePanel, StateKey::UiMemberList];
    pub(crate) fn id(self) -> &'static str {
        match self {
            StateKey::NavPage => "nav.page", StateKey::SpaceSelected => "space.selected", StateKey::SpaceSelectedDirect => "space.selected.direct",
            StateKey::SpaceSelectedClosed => "space.selected.closed", StateKey::CallActive => "call.active", StateKey::UiRailWide => "ui.rail_wide",
            StateKey::UiListHidden => "ui.list_hidden", StateKey::UnreadCount => "unread.count", StateKey::CallMuted => "call.muted",
            StateKey::NavCanBack => "nav.can_back", StateKey::NavCanForward => "nav.can_forward",
            StateKey::CallState => "call.state", StateKey::CallSpace => "call.space", StateKey::CallName => "call.name",
            StateKey::CallCamera => "call.camera", StateKey::CallSharing => "call.sharing", StateKey::UiProfilePanel => "ui.profile_panel",
            StateKey::VoiceDeafened => "voice.deafened",
            StateKey::UiMemberList => "ui.member_list",
        }
    }
    pub(crate) fn parse(s: &str) -> Option<StateKey> { Self::ALL.into_iter().find(|k| k.id() == s) }
}

/// A state key's value.
#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)]
pub(crate) enum StateVal<'a> { None, Bool(bool), Num(f64), Str(&'a str) }

/// Window width classes (`window.width_class`): narrow < 720 ≤ medium < 1100 ≤ wide.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub(crate) enum WidthClass { Narrow, Medium, Wide }

#[allow(dead_code)]
impl WidthClass {
    pub(crate) fn of(w: f32) -> WidthClass { if w < 720.0 { WidthClass::Narrow } else if w < 1100.0 { WidthClass::Medium } else { WidthClass::Wide } }
}

/// The state layouts switch on, packed: bits 0-3 the page, 4-5 the width class, 8 a space selected, 9 it is direct, 10 it
/// is closed, 11 a call is active, 12 the rail is wide, 13 the list is hidden. Equal bits mean an equal layout.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[allow(dead_code)]
pub(crate) struct StateBits(pub(crate) u64);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids_round_trip_through_parse() {
        let cases = [
            (Act::Tab(Tab::Contacts), json!({"page": "contacts"})), (Act::Back, json!({})), (Act::Forward, json!({})),
            (Act::Prev, json!({})), (Act::Next, json!({})), (Act::Search, json!({})), (Act::Prefs, json!({})), (Act::CreateSpace, json!({})),
            (Act::ToggleRail, json!({})), (Act::SpaceOpen("s1".into()), json!({"space": "s1"})),
            (Act::SpaceFavorite("s1".into(), true), json!({"space": "s1", "on": true})),
            (Act::CallStart { email: "a@b.c".into(), name: "A".into(), video: true }, json!({"email": "a@b.c", "name": "A", "video": true})),
            (Act::CallHangUp, json!({})), (Act::CallMute, json!({})), (Act::CallVideo, json!({})), (Act::VoiceMute, json!({})), (Act::VoiceDeafen, json!({})),
            (Act::PanelToggle(Panel::List), json!({"panel": "list"})), (Act::PanelToggle(Panel::Profile), json!({"panel": "profile"})),
            (Act::PanelToggle(Panel::Members), json!({"panel": "members"})), (Act::List(ListTab::Direct), json!({"tab": "direct"})),
            (Act::MenuStatus, json!({})), (Act::SpaceMenu("s1".into()), json!({"space": "s1"})), (Act::ProfileOpen("p".into()), json!({"person": "p"})),
            (Act::OpenDirect("p".into()), json!({"person": "p"})), (Act::CallJoin("s1".into()), json!({"space": "s1"})),
            (Act::SettingsAt(crate::ui::settings::nav::Page::Audio), json!({"page": "audio"})),
            (Act::ConvTab(ConvTab::Content), json!({"tab": "content"})), (Act::SpacePins("s1".into()), json!({"space": "s1"})),
            (Act::SpaceFind("s1".into()), json!({"space": "s1"})), (Act::SpaceSettingsMenu("s1".into()), json!({"space": "s1"})),
            (Act::CallIn { space: "s1".into(), video: true }, json!({"space": "s1", "video": true})), (Act::ComposerTool("gif"), json!({"tool": "gif"})),
            (Act::CallShare, json!({})), (Act::CallPopout, json!({})), (Act::NewMessage, json!({})),
            (Act::MenuAudio(true), json!({"side": "input"})), (Act::MenuAudio(false), json!({"side": "output"})),
        ];
        for (a, args) in cases { assert_eq!(Act::parse(a.id(), &args).as_ref(), Some(&a), "{}", a.id()); }
    }

    #[test]
    fn parse_refuses_unknown_ids_missing_arguments_and_built_in_only_actions() {
        assert_eq!(Act::parse("space.explode", &json!({})), None);
        assert_eq!(Act::parse("space.open", &json!({})), None);
        assert_eq!(Act::parse("nav.page", &json!({"page": "nowhere"})), None);
        assert_eq!(Act::parse("panel.toggle", &json!({"panel": "sidebar"})), None);
        for id in ["app.quit", "list.filter", "composer.command"] { assert_eq!(Act::parse(id, &json!({})), None, "{id}"); }
    }

    #[test]
    fn the_conversation_actions_a_theme_may_use() {
        assert_eq!(Act::parse("composer.tool", &json!({"tool": "explode"})), None);
        assert_eq!(Act::parse("conv.tab", &json!({"tab": "nowhere"})), None);
        // The people tab of a 1:1 conversation is its profile: both have the one id.
        assert_eq!(conv_tab_id(ConvTab::Profile), conv_tab_id(ConvTab::People));
        for id in ["conv.tab", "space.pins", "space.find", "menu.space_settings", "composer.tool"] { assert_eq!(theme_tier(id).map(|t| t.1), Some(None), "{id}"); }
        assert_eq!(theme_tier("call.start_in").map(|t| t.1), Some(Some("write.calls")));
    }

    #[test]
    fn the_call_controls_press_what_the_call_window_buttons_press() {
        // Mute, video and hang up through the bus are the window's CallActions, one flag each (finish_call_actions applies them).
        let one = |a: &Act| { let c = call_control(a).unwrap(); (c.hang, c.mute, c.video, c.answer, c.dismiss, c.message, c.contact, c.toggle_ring, c.reply.is_some()) };
        assert_eq!(one(&Act::CallHangUp), (true, false, false, false, false, false, false, false, false));
        assert_eq!(one(&Act::CallMute), (false, true, false, false, false, false, false, false, false));
        assert_eq!(one(&Act::CallVideo), (false, false, true, false, false, false, false, false, false));
        assert!(call_control(&Act::CallShare).is_none() && call_control(&Act::CallPopout).is_none(), "own paths: the share button, the pop out");
        // A theme may use them: the controls with the calls write tier, popping out freely.
        for id in ["call.hang_up", "call.mute", "call.video", "call.share"] { assert_eq!(theme_tier(id).map(|t| t.1), Some(Some("write.calls")), "{id}"); }
        assert_eq!(theme_tier("call.popout").map(|t| t.1), Some(None));
    }

    #[test]
    fn side_panels_toggle_on_their_own_and_start_closed() {
        let mut s = json!({});
        assert!(!panel_open(&s, Panel::Members) && !panel_open(&s, Panel::Profile));
        toggle_panel(&mut s, Panel::Members);
        assert!(panel_open(&s, Panel::Members) && !panel_open(&s, Panel::Profile), "the member list opens alone");
        assert_eq!(s["member_list"], json!(true), "remembered in the settings, so across spaces and restarts");
        toggle_panel(&mut s, Panel::Profile);
        assert!(panel_open(&s, Panel::Members) && panel_open(&s, Panel::Profile));
        toggle_panel(&mut s, Panel::Members);
        assert!(!panel_open(&s, Panel::Members) && panel_open(&s, Panel::Profile));
        toggle_panel(&mut s, Panel::List);
        assert_eq!(s, json!({"member_list": false, "profile_panel": true}), "the space list's state is not a setting");
    }

    #[test]
    fn every_page_id_parses_back() {
        for t in [Tab::Messaging, Tab::Meetings, Tab::Calling, Tab::Whiteboards, Tab::Contacts, Tab::Teams, Tab::Voicemail, Tab::Settings] {
            assert!(tab_parse(tab_id(t)) == Some(t));
        }
    }

    #[test]
    fn state_keys_and_width_classes() {
        for k in StateKey::ALL { assert_eq!(StateKey::parse(k.id()), Some(k)); }
        assert_eq!(StateKey::parse("nope"), None);
        assert_eq!(WidthClass::of(719.9), WidthClass::Narrow);
        assert_eq!(WidthClass::of(720.0), WidthClass::Medium);
        assert_eq!(WidthClass::of(1100.0), WidthClass::Wide);
    }
}
