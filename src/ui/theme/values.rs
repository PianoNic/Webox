//! Theme values beyond the Momentum colour tokens (docs/theming-engine.md, "Theme layer"): font roles, component colours,
//! lengths (radii, widths) and motion timings. Every value has a stable name (`font.body`, `chat_header.call_button.background`,
//! `card.radius`, `rail.expand`) and a default equal to the literal the UI used before, so the default theme looks exactly as
//! it did. A theme overrides values by name ([`set`]); the overrides are resolved once per theme change, never per frame.
//!
//! Reading is a thread-local array index: no strings, no locks, no allocation. The UI (main window, call windows) runs on one
//! thread, which is the thread that resolves the theme. Font sizes and lengths are stored as
//! `f32` bits; a component colour holds its override (premultiplied RGBA, 0 = none; a fully transparent override is
//! stored with alpha 1) and otherwise falls back to its default, which may refer to a core token of the active theme.
use super::{Th, TokenId};
use eframe::egui::{Color32, FontFamily, FontId};
use std::cell::Cell;

/// Declares one registry: an enum of ids, their names and defaults, the override storage, and the name lookup.
macro_rules! registry {
    ($(#[$m:meta])* $ty:ident, $store:ident, $default_ty:ty, $none:expr; $($(#[$vm:meta])* $id:ident = $name:literal => $def:expr),* $(,)?) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u16)]
        pub(crate) enum $ty { $($(#[$vm])* $id,)* }
        #[allow(dead_code)] // names and lookup serve the theme package loader
        impl $ty {
            pub(crate) const ALL: &'static [$ty] = &[$($ty::$id,)*];
            /// The value's name in theme files.
            pub(crate) const fn name(self) -> &'static str { [$($name,)*][self as usize] }
            /// The built-in default (the look of the Webex themes).
            pub(crate) const fn default_value(self) -> $default_ty { [$($def,)*][self as usize] }
            pub(crate) fn by_name(n: &str) -> Option<$ty> { Self::ALL.iter().copied().find(|v| v.name() == n) }
        }
        thread_local! { static $store: [Cell<u32>; $ty::ALL.len()] = const { [const { Cell::new($none) }; $ty::ALL.len()] }; }
    };
}

registry! {
    /// Text sizes by role, in points. The roles are a type scale: most of the UI uses `Body` (14) and `Secondary` (13).
    F, FONTS, f32, u32::MAX;
    Caption = "font.caption" => 12.0,
    Small = "font.small" => 12.5,
    Secondary = "font.secondary" => 13.0,
    Label = "font.label" => 13.5,
    Body = "font.body" => 14.0,
    BodyLarge = "font.body_large" => 14.5,
    Subtitle = "font.subtitle" => 15.0,
    Title = "font.title" => 16.0,
    Heading = "font.heading" => 18.0,
    Banner = "font.banner" => 20.0,
    Display = "font.display" => 22.0,
    Hero = "font.hero" => 26.0,
    /// The title of a dialog in the `"dialog": "footer"` look (theme manifest).
    DialogTitle = "font.dialog_title" => 20.0,
    /// Body text and buttons of a dialog in the `"dialog": "footer"` look.
    DialogBody = "font.dialog_body" => 16.0,
    DialogButton = "font.dialog_button" => 14.0,
}

impl F {
    /// The size of this role in the active theme.
    #[inline]
    pub(crate) fn px(self) -> f32 {
        let v = FONTS.with(|a| a[self as usize].get());
        if v == u32::MAX { self.default_value() } else { f32::from_bits(v) }
    }
    /// The regular font of this role.
    #[inline]
    pub(crate) fn font(self) -> FontId { FontId::proportional(self.px()) }
    /// The semibold font of this role.
    #[inline]
    pub(crate) fn semibold(self) -> FontId { FontId::new(self.px(), FontFamily::Name("semibold".into())) }
}

registry! {
    /// Lengths in points: corner radii, bar widths. Spacing that density controls stays in `density::Metrics`.
    L, LENGTHS, f32, u32::MAX;
    /// The rounded cards: the space list, the conversation, settings and pages.
    CardRadius = "card.radius" => 10.0,
    /// The space list card's width (stored per person; this is the default), narrowest and widest.
    ListWidth = "space_list.width" => 367.0,
    ListWidthMin = "space_list.width.min" => 280.0,
    ListWidthMax = "space_list.width.max" => 400.0,
    /// What the conversation keeps beside the space list when the list is dragged wider.
    ConvWidthMin = "conversation.width.min" => 560.0,
    /// The flat space list (`space_list` variant `style: flat`): its top-left corner, and the footer view's height and inset.
    ListCorner = "space_list.corner" => 12.0,
    FooterHeight = "space_list.footer.height" => 58.0,
    FooterInset = "space_list.footer.inset" => 8.0,
    /// Icon buttons of the pill header, the boxed composer and their views: square size, icon size, gap.
    IconButton = "icon_button.size" => 32.0,
    IconButtonIcon = "icon_button.icon" => 20.0,
    IconButtonGap = "icon_button.gap" => 8.0,
    /// Dialogs in the `"dialog": "footer"` look (theme manifest): corner radius, the small width (confirmations), the padding
    /// of header, body and footer, the buttons' height, radius and smallest width, the text fields' radius.
    DialogRadius = "dialog.radius" => 8.0,
    DialogWidth = "dialog.width" => 440.0,
    DialogPad = "dialog.padding" => 16.0,
    DialogButtonHeight = "dialog.button.height" => 38.0,
    DialogButtonRadius = "dialog.button.radius" => 3.0,
    DialogButtonMin = "dialog.button.width.min" => 96.0,
    DialogInputRadius = "dialog.input.radius" => 3.0,
    /// Menus and popovers in the `"popups": "flat"` look (theme manifest): the surface's corner radius and inner padding, the
    /// smallest menu width, the rows' height and corner radius, a tooltip's corner radius, a person's popout width.
    MenuRadius = "menu.radius" => 8.0,
    MenuPad = "menu.padding" => 8.0,
    MenuWidth = "menu.width" => 188.0,
    MenuWidthMax = "menu.width.max" => 260.0,
    MenuItemHeight = "menu.item.height" => 32.0,
    MenuItemRadius = "menu.item.radius" => 2.0,
    TooltipRadius = "tooltip.radius" => 4.0,
    UserPopoutWidth = "user_popout.width" => 300.0,
    /// Selects (combo boxes) in the flat look: the field's and the list's corner radius, the field's and the rows' height, the
    /// list's greatest height.
    SelectRadius = "select.radius" => 4.0,
    SelectHeight = "select.height" => 40.0,
    SelectRowHeight = "select.row.height" => 40.0,
    SelectListMax = "select.list.height.max" => 216.0,
}

impl L {
    #[inline]
    pub(crate) fn get(self) -> f32 {
        let v = LENGTHS.with(|a| a[self as usize].get());
        if v == u32::MAX { self.default_value() } else { f32::from_bits(v) }
    }
}

registry! {
    /// Animation durations in seconds.
    M, MOTION, f32, u32::MAX;
    /// The rail opening to its labelled width and closing again.
    RailExpand = "motion.rail.expand" => 0.18,
}

impl M {
    #[inline]
    pub(crate) fn secs(self) -> f32 {
        let v = MOTION.with(|a| a[self as usize].get());
        if v == u32::MAX { self.default_value() } else { f32::from_bits(v) }
    }
}

/// The default of a component colour.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Def {
    /// The same in every theme (0xRRGGBB).
    Rgb(u32),
    /// Light themes, dark themes (0xRRGGBB each).
    LightDark(u32, u32),
    /// A core token of the active theme.
    #[allow(dead_code)] // the first theme packages refer to core tokens
    Tok(TokenId),
    /// 0xRRGGBB at an opacity (0 to 1), the same in every theme.
    Alpha(u32, f32),
    /// A colour role of the active theme (a theme package's `roles`), so a component follows the theme's palette.
    Role(fn(&Th) -> Color32),
}

// Role defaults of the settings layer (`settings_page` variants `frame: overlay`, `controls: pill`).
fn r_card(t: &Th) -> Color32 { t.card }
fn r_conv(t: &Th) -> Color32 { t.conv }
fn r_selected(t: &Th) -> Color32 { t.selected }
fn r_hover(t: &Th) -> Color32 { t.hover }
fn r_text2(t: &Th) -> Color32 { t.text2 }
/// Between the secondary and the primary text: a slightly lighter outline under the pointer.
fn r_text2_lit(t: &Th) -> Color32 { t.text2.lerp_to_gamma(t.text1, 0.5) }
fn r_sep(t: &Th) -> Color32 { t.sep }
fn r_green(t: &Th) -> Color32 { t.green }
fn r_accent(t: &Th) -> Color32 { t.accent }
fn r_text1(t: &Th) -> Color32 { t.text1 }
fn r_search(t: &Th) -> Color32 { t.search }
fn r_pill(t: &Th) -> Color32 { t.pill }

registry! {
    /// Colours of single components that are not a Momentum token.
    C, COLORS, Def, 0;
    /// The ring around the profile picture in the header.
    HeaderAvatarRing = "header.avatar.ring" => Def::LightDark(0x454545, 0xCFCFCF),
    /// The header's video and audio call buttons, and "join the running meeting": emerald, with hover and pressed shades.
    CallButton = "chat_header.call_button.background" => Def::Rgb(0x248052),
    CallButtonHover = "chat_header.call_button.background:hovered" => Def::Rgb(0x1C5E3D),
    CallButtonDown = "chat_header.call_button.background:pressed" => Def::Rgb(0x17422C),
    /// The header's screen-share button.
    ShareButton = "chat_header.share_button.background" => Def::Rgb(0x0A78CC),
    ShareButtonHover = "chat_header.share_button.background:hovered" => Def::Rgb(0x08599C),
    ShareButtonDown = "chat_header.share_button.background:pressed" => Def::Rgb(0x103C63),
    /// The blue "jump to the latest" and "new messages" buttons of the message list.
    JumpButton = "message_list.jump_button.background" => Def::Rgb(0x1170CF),
    JumpButtonHover = "message_list.jump_button.background:hovered" => Def::Rgb(0x0353A8),
    JumpButtonDown = "message_list.jump_button.background:pressed" => Def::Rgb(0x063A75),
    /// Text of destructive menu entries and failures ("Delete", "Leave", removed text in an edit history).
    Danger = "menu.danger.text" => Def::LightDark(0xD43519, 0xF55868),
    /// Added text in an edit history.
    Added = "message_list.diff.added" => Def::LightDark(0x1A7F37, 0x85E89D),
    /// The filled red button of a confirmation dialog.
    DialogDanger = "dialog.button.danger.background" => Def::Rgb(0xD43519),
    DialogDangerHover = "dialog.button.danger.background:hovered" => Def::Rgb(0xA12512),
    /// The filled primary button of a confirmation dialog, and its text.
    DialogPrimary = "dialog.button.primary.background" => Def::LightDark(0x121212, 0xF2F3F1),
    DialogPrimaryHover = "dialog.button.primary.background:hovered" => Def::LightDark(0x2B2B2B, 0xDCDDDB),
    DialogPrimaryText = "dialog.button.primary.text" => Def::LightDark(0xFFFFFF, 0x121212),
    /// The `"dialog": "footer"` look (theme manifest): the dimmed window behind, the card, its footer strip, title, text,
    /// the close X (and hovered), the text-style secondary button, and the filled text fields inside.
    DialogBackdrop = "dialog.backdrop" => Def::Alpha(0x000000, 0.7),
    DialogBackground = "dialog.background" => Def::LightDark(0xFFFFFF, 0x313338),
    DialogFooter = "dialog.footer.background" => Def::LightDark(0xF2F3F5, 0x2B2D31),
    DialogTitle = "dialog.title.text" => Def::LightDark(0x060607, 0xF2F3F5),
    DialogText = "dialog.body.text" => Def::LightDark(0x4E5058, 0xB5BAC1),
    DialogClose = "dialog.close.icon" => Def::LightDark(0x5C5E66, 0xB5BAC1),
    DialogCloseHover = "dialog.close.icon:hovered" => Def::LightDark(0x2E3035, 0xDBDEE1),
    DialogLinkText = "dialog.button.secondary.text" => Def::LightDark(0x313338, 0xFFFFFF),
    DialogInput = "dialog.input.background" => Def::LightDark(0xE3E5E8, 0x1E1F22),
    DialogInputText = "dialog.input.text" => Def::LightDark(0x313338, 0xDBDEE1),
    /// The compact @mention popup (`conversation` variant `mentions: compact`): its surface, and the selected or hovered row.
    MentionPopup = "mention_popup.background" => Def::LightDark(0xF2F3F5, 0x2B2D31),
    MentionPopupSelected = "mention_popup.row.background:selected" => Def::LightDark(0xE0E1E5, 0x35373C),
    /// The `"popups": "flat"` look (theme manifest): the menus' and popovers' surface, row text, the hovered row (the accent with
    /// white text), a destructive row's hover, the separators; the tooltips' surface.
    MenuBackground = "menu.background" => Def::LightDark(0xFFFFFF, 0x111214),
    MenuText = "menu.item.text" => Def::LightDark(0x4E5058, 0xB5BAC1),
    MenuHover = "menu.item.background:hovered" => Def::Alpha(0x97979F, 0.16),
    MenuPressed = "menu.item.background:pressed" => Def::Alpha(0x97979F, 0.24),
    MenuHoverText = "menu.item.text:hovered" => Def::Role(r_text1),
    MenuDangerHover = "menu.danger.background:hovered" => Def::Alpha(0xDA373C, 0.12),
    MenuSeparator = "menu.separator" => Def::LightDark(0xE1E2E4, 0x2E2F34),
    MenuBorder = "menu.border" => Def::LightDark(0xE3E5E8, 0x1E1F22),
    TooltipBackground = "tooltip.background" => Def::LightDark(0xFFFFFF, 0x111214),
    /// Selects (combo boxes) in the flat look: the filled field (and hovered), its text and chevron; the open list's surface,
    /// its border and a hovered row.
    SelectBackground = "select.background" => Def::LightDark(0xE3E5E8, 0x1E1F22),
    SelectBackgroundHover = "select.background:hovered" => Def::LightDark(0xDADCE0, 0x232428),
    SelectText = "select.text" => Def::LightDark(0x313338, 0xDBDEE1),
    SelectList = "select.list.background" => Def::LightDark(0xF2F3F5, 0x2B2D31),
    SelectListBorder = "select.list.border" => Def::LightDark(0xE3E5E8, 0x1E1F22),
    SelectRowHover = "select.row.background:hovered" => Def::LightDark(0xE0E1E5, 0x35373C),
    /// Borders and dividers of the composer's popups (mentions, actions).
    ComposerPopupBorder = "composer.popup.border" => Def::LightDark(0xEDEDED, 0x3B3B3B),
    /// The outline of the send button group.
    ComposerSendBorder = "composer.send.border" => Def::LightDark(0xCCCCCC, 0x3B3B3B),
    /// Composer glyphs that are not active (the send arrow without text, the AI sparkle).
    ComposerIconDim = "composer.icon.dim" => Def::Rgb(0x6F6F6F),
    /// The search field of the global search popup.
    SearchField = "search.field.background" => Def::LightDark(0xEDEDED, 0x3B3B3B),
    /// Upload and download progress of pictures and videos in messages.
    MediaProgress = "message_list.media.progress" => Def::Rgb(0x1170CF),
    /// The loading spinner's track and its moving part.
    SpinnerTrack = "spinner.track" => Def::Rgb(0x8F8F8F),
    SpinnerCursor = "spinner.cursor" => Def::Rgb(0x64B4FA),
    /// The thumb of the thin scroll bar (Night Chat's side lists, views' lists with `"scrollbar": "thin"`).
    ScrollThinHandle = "scroll.thin.handle" => Def::Rgb(0x5F606A),
    /// The thumb of the message list's bar in a theme with `"scrollbars": "thin"` (no track, no arrows), and under the pointer.
    ScrollThumb = "scroll.thumb" => Def::Rgb(0x1A1B1E),
    ScrollThumbHover = "scroll.thumb:hovered" => Def::Rgb(0x2B2D31),
    /// Presence dots (a theme with `"presence": "dots"`): available, away / quiet hours / out of office, do not disturb,
    /// inactive or offline. Discord's web client's status colours (GREEN_NEW_38, YELLOW_NEW_30, RED_NEW_46, NEUTRAL_34).
    PresenceOnline = "presence.online" => Def::Rgb(0x45A366),
    PresenceIdle = "presence.idle" => Def::Rgb(0xFFC04E),
    PresenceDnd = "presence.dnd" => Def::Rgb(0xDA3E44),
    PresenceOffline = "presence.offline" => Def::Rgb(0x84858D),
    /// Night Chat's self panel under the space list and the empty "Active now" card, and the panel's border.
    NightPanel = "night.panel.background" => Def::Rgb(0x202024),
    NightPanelBorder = "night.panel.border" => Def::Rgb(0x252529),
    /// The flat space list's 1 pt line along its top and left edges round its corner (Discord's `.sidebarList`:
    /// `border-top` / `border-inline-start: 1px solid var(--app-frame-border)`).
    SpaceListBorder = "space_list.border" => Def::Role(r_sep),
    /// The self panel's microphone and headphones buttons while muted / deafened: the slashed icon in red on a red tint.
    SelfPanelActive = "self_panel.button.active" => Def::Rgb(0xF23F43),
    SelfPanelActiveBg = "self_panel.button.background:active" => Def::Alpha(0xF23F43, 0.12),
    SelfPanelActiveBgHover = "self_panel.button.background:active_hovered" => Def::Alpha(0xF23F43, 0.2),
    /// Night Chat's ghost buttons (self panel) on hover: #97979f at 16 %.
    NightButtonHover = "night.button.background:hovered" => Def::Alpha(0x97979F, 0.16),
    /// Night Chat's "Active now" cards.
    NightCard = "night.card.background" => Def::Rgb(0x242429),
    NightCardHover = "night.card.background:hovered" => Def::Rgb(0x28282D),
    /// The title bar's back and forward buttons (header `lead` views) when there is nowhere to go.
    HeaderNavDisabled = "header.nav.disabled" => Def::Alpha(0x97979F, 0.35),
    /// The `pills` reactions under a message: fill, border and hover; mine take the accent.
    ReactionBg = "message_list.reaction.background" => Def::LightDark(0xEBEBED, 0x232327),
    ReactionBgHover = "message_list.reaction.background:hovered" => Def::LightDark(0xE0E0E3, 0x2A2A2F),
    ReactionBorder = "message_list.reaction.border" => Def::Alpha(0x97979F, 0.12),
    /// The floating hover toolbar of a message (`conversation` variant `toolbar: float`): surface, border and a button under
    /// the pointer.
    ToolbarBg = "message_list.toolbar.background" => Def::LightDark(0xFFFFFF, 0x2B2D31),
    ToolbarBorder = "message_list.toolbar.border" => Def::LightDark(0xE1E2E4, 0x1E1F22),
    ToolbarButtonHover = "message_list.toolbar.button:hovered" => Def::LightDark(0xEBEBED, 0x393A41),
    /// Popouts of the layout variants (the header's `profile: card`, the conversation's `pickers: tabs`): their surface, the
    /// cards and tiles inside them and their hover.
    Popout = "popout.background" => Def::LightDark(0xFFFFFF, 0x1E1E22),
    PopoutCard = "popout.card.background" => Def::LightDark(0xF2F3F5, 0x27272C),
    PopoutCardHover = "popout.card.background:hovered" => Def::LightDark(0xE6E7EA, 0x303036),
    /// The profile card's banner when there is no cover picture.
    ProfileCardBanner = "profile_card.banner" => Def::LightDark(0xC9CBD1, 0x3B3C44),
    /// The profile panel beside a 1:1 conversation (`conversation` variant `profile_panel: side`): its surface, the card with
    /// the details, the round buttons on the banner (white glyphs) and the full-width button at the bottom.
    ProfilePanel = "profile_panel.background" => Def::Role(r_card),
    /// The profile panel's 1 pt ring (Discord's `--shadow-border` round the profile sidebar: white at 8 % in its dark themes,
    /// black at 8 % in the light one), its only edge: no drop shadow.
    ProfilePanelBorder = "profile_panel.border" => Def::Role(r_sep),
    ProfilePanelCard = "profile_panel.card.background" => Def::Role(r_conv),
    ProfilePanelBannerButton = "profile_panel.banner_button.background" => Def::Alpha(0x000000, 0.45),
    ProfilePanelBannerButtonHover = "profile_panel.banner_button.background:hovered" => Def::Alpha(0x000000, 0.65),
    ProfilePanelButton = "profile_panel.button.background" => Def::Role(r_pill),
    ProfilePanelButtonHover = "profile_panel.button.background:hovered" => Def::Role(r_selected),
    /// The member list beside a group space (`conversation` variant `member_list: side`): its surface (the channel list's),
    /// a member's row under the pointer, the names (brighter under the pointer) and the small tag of bots and external people.
    MemberList = "member_list.background" => Def::Role(r_card),
    /// The 1 pt seam at the member list's left edge (Discord's `border-inline-start: 1px solid var(--border-subtle)`).
    MemberListBorder = "member_list.border" => Def::Role(r_sep),
    MemberListRowHover = "member_list.row.background:hovered" => Def::Role(r_hover),
    MemberListName = "member_list.name.text" => Def::Role(r_text2_lit),
    MemberListNameHover = "member_list.name.text:hovered" => Def::Role(r_text1),
    MemberListTag = "member_list.tag.background" => Def::Role(r_accent),
    /// The message search of `conversation` variant `search: side`: the box in the chat header, its filter chips, the
    /// results panel, the result cards (and under the pointer) and the marked match in a result.
    SearchBox = "search_box.background" => Def::Role(r_search),
    SearchBoxChip = "search_box.chip.background" => Def::Alpha(0x5865F2, 0.30),
    SearchPanel = "search_panel.background" => Def::Role(r_card),
    SearchPanelCard = "search_panel.card.background" => Def::Role(r_conv),
    SearchPanelCardHover = "search_panel.card.background:hovered" => Def::Role(r_pill),
    SearchPanelMatch = "search_panel.match.background" => Def::Alpha(0xF0B232, 0.30),
    /// The settings layer (`settings_page` variant `frame: overlay`): the sidebar region and the content region.
    SettingsSidebar = "settings.sidebar.background" => Def::Role(r_card),
    SettingsContent = "settings.content.background" => Def::Role(r_conv),
    /// Its navigation rows (selected, hovered) and the category headers over them.
    SettingsNavSelected = "settings.nav.row.background:selected" => Def::Role(r_selected),
    SettingsNavHover = "settings.nav.row.background:hovered" => Def::Role(r_hover),
    SettingsHeader = "settings.header.text" => Def::Role(r_text2),
    /// Dividers between navigation groups and between page sections.
    SettingsDivider = "settings.divider" => Def::Role(r_sep),
    /// The search field and the text fields of the pages.
    SettingsInput = "settings.input.background" => Def::Role(r_search),
    /// The pill controls (`settings_page` variant `controls: pill`): the switch on and off, its knob.
    SettingsToggleOn = "settings.toggle.on" => Def::Role(r_green),
    SettingsToggleOff = "settings.toggle.off" => Def::Role(r_text2),
    SettingsToggleKnob = "settings.toggle.knob" => Def::Rgb(0xFFFFFF),
    /// A radio option's card, hovered and selected, and the selected option's ring.
    SettingsRadio = "settings.radio.background" => Def::Role(r_card),
    SettingsRadioHover = "settings.radio.background:hovered" => Def::Role(r_hover),
    SettingsRadioSelected = "settings.radio.background:selected" => Def::Role(r_selected),
    SettingsRadioRing = "settings.radio.ring" => Def::Role(r_accent),
    /// A bare check box (the rows of Customize the interface): the checked fill (a white check on it), the 2 px border of an
    /// empty one, and that border under the pointer.
    SettingsCheckbox = "settings.checkbox.checked" => Def::Role(r_accent),
    SettingsCheckboxBorder = "settings.checkbox.border" => Def::Role(r_text2),
    SettingsCheckboxBorderHover = "settings.checkbox.border:hovered" => Def::Role(r_text2_lit),
    /// The slider's track, its filled part and its grabber.
    SettingsSliderTrack = "settings.slider.track" => Def::Role(r_selected),
    SettingsSliderFill = "settings.slider.fill" => Def::Role(r_accent),
    SettingsSliderGrabber = "settings.slider.grabber" => Def::Rgb(0xFFFFFF),
    /// Secondary buttons, and the primary (accent filled) button.
    SettingsButton = "settings.button.secondary.background" => Def::Role(r_pill),
    SettingsButtonHover = "settings.button.secondary.background:hovered" => Def::Role(r_selected),
    SettingsPrimary = "settings.button.primary.background" => Def::Role(r_accent),
}

impl Th {
    /// A component colour of this theme: the theme's override, or the default.
    #[inline]
    pub(crate) fn c(&self, c: C) -> Color32 {
        let v = COLORS.with(|a| a[c as usize].get());
        if v != 0 { return unpack(v); }
        match c.default_value() {
            Def::Rgb(v) => crate::hex(v),
            Def::LightDark(l, d) => crate::hex(if self.light { l } else { d }),
            Def::Alpha(v, a) => crate::alpha(crate::hex(v), a),
            Def::Tok(id) => self.at(id),
            Def::Role(f) => f(self),
        }
    }
}

impl C {
    /// A colour whose default is the same in every theme (`Def::Rgb`), for code that has no `Th` at hand: the theme's
    /// override, or the default.
    #[inline]
    pub(crate) fn fixed(self) -> Color32 {
        let v = COLORS.with(|a| a[self as usize].get());
        if v != 0 { return unpack(v); }
        match self.default_value() { Def::Rgb(v) => crate::hex(v), Def::Alpha(v, a) => crate::alpha(crate::hex(v), a), _ => { debug_assert!(false, "{} depends on the theme", self.name()); Color32::MAGENTA } }
    }
}

fn pack(c: Color32) -> u32 { u32::from_be_bytes(c.to_array()).max(1) }
fn unpack(v: u32) -> Color32 { let [r, g, b, a] = v.to_be_bytes(); Color32::from_rgba_premultiplied(r, g, b, a) }

/// A value a theme sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Value { Px(f32), Color(Color32) }

/// Sets one value by name; false for an unknown name or a value of the wrong kind. Called while a theme is resolved.
pub(crate) fn set(name: &str, v: Value) -> bool {
    match v {
        Value::Px(x) if x.is_finite() && x >= 0.0 => {
            if let Some(f) = F::by_name(name) { FONTS.with(|a| a[f as usize].set(x.to_bits())); return true; }
            if let Some(l) = L::by_name(name) { LENGTHS.with(|a| a[l as usize].set(x.to_bits())); return true; }
            if let Some(m) = M::by_name(name) { MOTION.with(|a| a[m as usize].set(x.to_bits())); return true; }
            false
        }
        Value::Color(c) => C::by_name(name).map(|i| COLORS.with(|a| a[i as usize].set(pack(c)))).is_some(),
        _ => false,
    }
}

/// Whether `set(name, v)` would take the value: a known name of the right kind (checked when a theme package loads).
pub(crate) fn valid(name: &str, v: Value) -> bool {
    match v {
        Value::Px(x) => x.is_finite() && x >= 0.0 && (F::by_name(name).is_some() || L::by_name(name).is_some() || M::by_name(name).is_some()),
        Value::Color(_) => C::by_name(name).is_some(),
    }
}

/// Back to the built-in defaults (no theme package active).
pub(crate) fn reset() {
    FONTS.with(|a| a.iter().for_each(|c| c.set(u32::MAX)));
    LENGTHS.with(|a| a.iter().for_each(|c| c.set(u32::MAX)));
    MOTION.with(|a| a.iter().for_each(|c| c.set(u32::MAX)));
    COLORS.with(|a| a.iter().for_each(|c| c.set(0)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_namespaced() {
        let mut all: Vec<&str> = F::ALL.iter().map(|v| v.name()).chain(L::ALL.iter().map(|v| v.name()))
            .chain(M::ALL.iter().map(|v| v.name())).chain(C::ALL.iter().map(|v| v.name())).collect();
        assert!(all.iter().all(|n| n.contains('.') && !n.contains(' ')));
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n, "duplicate value names");
    }

    #[test]
    fn overrides_apply_and_reset() {
        // The store is per thread, and every test runs on its own thread.
        let t = Th::of(crate::ThemeId::Dark);
        assert_eq!(F::Body.px(), 14.0);
        assert!(set("font.body", Value::Px(15.0)));
        assert_eq!(F::Body.px(), 15.0);
        assert!(set("card.radius", Value::Px(14.0)));
        assert_eq!(L::CardRadius.get(), 14.0);
        assert_eq!(t.c(C::HeaderAvatarRing), crate::hex(0xCFCFCF));
        assert!(set("header.avatar.ring", Value::Color(Color32::TRANSPARENT)));
        assert!(t.c(C::HeaderAvatarRing).a() <= 1);
        assert!(!set("font.nope", Value::Px(1.0)));
        assert!(!set("font.body", Value::Px(f32::NAN)));
        assert!(!set("font.body", Value::Color(Color32::RED)));
        reset();
        assert_eq!(F::Body.px(), 14.0);
        assert_eq!(L::CardRadius.get(), 10.0);
        assert_eq!(t.c(C::HeaderAvatarRing), crate::hex(0xCFCFCF));
    }
}
