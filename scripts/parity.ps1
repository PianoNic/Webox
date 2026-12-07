# Pixel-parity harness (docs/theming-engine.md, phase 0). Renders a fixed list of scenes with `--sample --screenshot` and compares
# them pixel by pixel against a baseline, so a refactor can prove "no visual change".
#
#   Render:   pwsh scripts/parity.ps1 -Exe <webox.exe> -Out <dir> [-Only <regex>] [-Jobs 4] [-All]
#   Compare:  pwsh scripts/parity.ps1 -Baseline <dir> -Current <dir> [-Diff <dir>]
#   Both:     pwsh scripts/parity.ps1 -BaseExe <main webox.exe> -Exe <branch webox.exe> -Out <dir> [-Diff <dir>]
#
# Every scene runs with its own empty config folder (APPDATA / LOCALAPPDATA / XDG_* point into a scratch folder, never the real
# account), English UI text (WEBOX_LANG=en) and no update check. Scenes that need the Pride Theme copy
# collabhost_pride_theme.<dll|so|dylib> from the exe's folder into that scratch config. The exit code is the number of scenes that
# differ (0 = identical). A differing scene gets <name>.diff.png in -Diff: changed pixels red over a dimmed copy of the baseline
# (Windows; elsewhere both pictures are copied there).
param(
    [string]$Exe, [string]$Out, [string]$BaseExe,
    [string]$Baseline, [string]$Current, [string]$Diff,
    [string]$Only = '.', [int]$Jobs = 4, [switch]$List, [switch]$All
)
$ErrorActionPreference = 'Stop'

# name -> environment. Keep names stable: they are the baseline file names.
$Scenes = [ordered]@{
    'start'                 = @{}
    'dark'                  = @{ WEBOX_SHOT_THEME = 'dark' }
    'light'                 = @{ WEBOX_SHOT_THEME = 'light' }
    'jade_light'            = @{ WEBOX_SHOT_THEME = 'MomentumJadeLight' }
    'compact'               = @{ WEBOX_SHOT_DENSITY = 'compact' }
    'compact_view'          = @{ WEBOX_SHOT_COMPACT_VIEW = '1' }
    'compact_light'         = @{ WEBOX_SHOT_DENSITY = 'compact'; WEBOX_SHOT_THEME = 'light' }
    'zoom125'               = @{ WEBOX_SHOT_ZOOM = '1.25' }
    'wide_rail'             = @{ WEBOX_SHOT_WIDE = '1' }
    'narrow'                = @{ WEBOX_SHOT_SIZE = '900x640' }
    'direct'                = @{ WEBOX_SHOT_OPEN = 's2' }
    'draft'                 = @{ WEBOX_SHOT_DRAFT = 's3' }
    'menu_gear'             = @{ WEBOX_SHOT_MENU = 'gear' }
    'menu_status'           = @{ WEBOX_SHOT_MENU = 'status' }
    'menu_filters'          = @{ WEBOX_SHOT_MENU = 'filters' }
    'menu_more'             = @{ WEBOX_SHOT_MENU = 'more' }
    'menu_row'              = @{ WEBOX_SHOT_MENU = 'row' }
    'menu_status_light'     = @{ WEBOX_SHOT_MENU = 'status'; WEBOX_SHOT_THEME = 'light' }
    'call_ringing'          = @{ WEBOX_SHOT_CALL = 'ringing' }
    'call_connected'        = @{ WEBOX_SHOT_CALL = 'connected' }
    'call_incoming'         = @{ WEBOX_SHOT_CALL = 'incoming' }
    'call_menu'             = @{ WEBOX_SHOT_CALL = 'menu' }
    'create_space'          = @{ WEBOX_SHOT_CREATE = '1' }
    'emoji'                 = @{ WEBOX_SHOT_EMOJI = '1' }
    'shortcuts_search'      = @{ WEBOX_SHOT_SHORTCUTS = 'search' }
    'profile'               = @{ WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_TABS = 'profile' }
    'people'                = @{ WEBOX_SHOT_TABS = 'people' }
    'content'               = @{ WEBOX_SHOT_TABS = 'content' }
    'links'                 = @{ WEBOX_SHOT_TABS = 'links' }
    'meetings_tab'          = @{ WEBOX_SHOT_TABS = 'meetings' }
    'apps'                  = @{ WEBOX_SHOT_TABS = 'apps' }
    'find'                  = @{ WEBOX_SHOT_TABS = 'find' }
    'pins'                  = @{ WEBOX_SHOT_TABS = 'pins' }
    'search_empty'          = @{ WEBOX_SHOT_SEARCH = '1' }
    'search_q'              = @{ WEBOX_SHOT_SEARCH = 'an' }
    'search_people'         = @{ WEBOX_SHOT_SEARCH = 'ma' }
    'search_messages'       = @{ WEBOX_SHOT_SEARCH = 'the'; WEBOX_SHOT_SEARCH_FULL = 'messages' }
    'search_files'          = @{ WEBOX_SHOT_SEARCH = 'report'; WEBOX_SHOT_SEARCH_FULL = 'files' }
    'card'                  = @{ WEBOX_SHOT_CARD = '1' }
    'page_meetings'         = @{ WEBOX_SHOT_TAB = 'meetings' }
    'page_contacts'         = @{ WEBOX_SHOT_TAB = 'contacts' }
    'page_contacts_sel'     = @{ WEBOX_SHOT_TAB = 'contacts'; WEBOX_SHOT_SEL = '1' }
    'page_teams'            = @{ WEBOX_SHOT_TAB = 'teams' }
    'page_teams_sel'        = @{ WEBOX_SHOT_TAB = 'teams'; WEBOX_SHOT_SEL = '0' }
    'page_teams_new'        = @{ WEBOX_SHOT_TAB = 'teams'; WEBOX_SHOT_NEWTEAM = '1' }
    'page_whiteboards'      = @{ WEBOX_SHOT_TAB = 'whiteboards' }
    'set_general'           = @{ WEBOX_SHOT_SETTINGS = 'general' }
    'set_audio'             = @{ WEBOX_SHOT_SETTINGS = 'audio' }
    'set_notifications'     = @{ WEBOX_SHOT_SETTINGS = 'notifications' }
    'set_messaging'         = @{ WEBOX_SHOT_SETTINGS = 'messaging' }
    'set_appearance'        = @{ WEBOX_SHOT_SETTINGS = 'appearance' }
    'set_appearance_light'  = @{ WEBOX_SHOT_SETTINGS = 'appearance'; WEBOX_SHOT_THEME = 'light' }
    'set_accessibility'     = @{ WEBOX_SHOT_SETTINGS = 'accessibility' }
    'set_shortcuts'         = @{ WEBOX_SHOT_SETTINGS = 'shortcuts' }
    'set_calling'           = @{ WEBOX_SHOT_SETTINGS = 'calling' }
    'set_customize'         = @{ WEBOX_SHOT_SETTINGS = 'customize' }
    'set_search'            = @{ WEBOX_SHOT_SETTINGS = 'general'; WEBOX_SHOT_SETTINGS_SEARCH = 'theme' }
    'plugins_installed'     = @{ WEBOX_SHOT_SETTINGS = 'plugins' }
    'plugins_available'     = @{ WEBOX_SHOT_SETTINGS = 'plugins'; WEBOX_SHOT_PLUGIN_TAB = 'available' }
    'plugins_warning'       = @{ WEBOX_SHOT_SETTINGS = 'plugins'; WEBOX_SHOT_PLUGIN_WARN = '1' }
    'plugins_repos'         = @{ WEBOX_SHOT_SETTINGS = 'plugins'; WEBOX_SHOT_PLUGIN_TAB = 'repos' }
    'plugin_detail_gif'     = @{ WEBOX_SHOT_SETTINGS = 'plugins'; WEBOX_SHOT_PLUGIN_DETAIL = 'builtin.gif-extras' }
    'spaces_row_menu'       = @{ WEBOX_SHOT_SPACES_ROW = 's3' }
    # Pride Theme (palette, accents and decorations through the plugin ABI).
    'pride_rainbow_dark'    = @{ PRIDE = 'rainbow' }
    'pride_rainbow_light'   = @{ PRIDE = 'rainbow'; WEBOX_SHOT_THEME = 'light' }
    'pride_trans_dark'      = @{ PRIDE = 'trans' }
    'pride_bi_light'        = @{ PRIDE = 'bi'; WEBOX_SHOT_THEME = 'light' }
    'pride_menu_dark'       = @{ PRIDE = 'rainbow'; WEBOX_SHOT_MENU = 'status' }
    'pride_settings_dark'   = @{ PRIDE = 'progress'; WEBOX_SHOT_SETTINGS = 'plugins'; WEBOX_SHOT_PLUGIN_DETAIL = 'collabhost_pride_theme' }
    'pride_wide_dark'       = @{ PRIDE = 'rainbow'; WEBOX_SHOT_WIDE = '1' }
    # Night Chat (the built-in theme package themes/night-chat): the server bar, one-line rows, the header bar, its palette.
    'night_chat'            = @{ WEBOX_SHOT_NIGHT = '1' }
    'night_chat_direct'     = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's2' }
    # The profile panel beside a direct chat: with the person's cover (dark and light), and without one (the banner takes
    # the colour of their picture).
    'night_chat_profile'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_PROFILE_PANEL = '1' }
    'night_chat_profile_light' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_PROFILE_PANEL = '1'; WEBOX_SHOT_THEME = 'light' }
    'night_chat_profile_tint'  = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's9'; WEBOX_SHOT_PROFILE_PANEL = '1' }
    'night_chat_menu'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_MENU = 'status' }
    'night_chat_settings'   = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'appearance' }
    'night_chat_set_general'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'general' }
    'night_chat_set_notifications' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'notifications' }
    'night_chat_set_smartaudio'    = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'smartaudio' }
    'night_chat_set_plugins'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'plugins' }
    'night_chat_set_search'        = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'general'; WEBOX_SHOT_SETTINGS_SEARCH = 'theme' }
    'night_chat_set_wide'          = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'accessibility'; WEBOX_SHOT_SIZE = '1920x1080' }
    # The settings layer's width: navigation at the left edge and the page right after it (narrow and ordinary windows),
    # moving towards the middle only on very wide ones; the German labels and search hint fit the navigation.
    'night_chat_set_narrow'        = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'general'; WEBOX_SHOT_SIZE = '1000x700' }
    'night_chat_set_ultrawide'     = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'general'; WEBOX_SHOT_SIZE = '2560x1080' }
    'night_chat_set_german'        = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'share'; WEBOX_LANG = 'de' }
    'discord_set_general'          = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'general' }
    'discord_set_narrow'           = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'appearance'; WEBOX_SHOT_SIZE = '1000x700' }
    'discord_set_wide'             = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'accessibility'; WEBOX_SHOT_SIZE = '1920x1080' }
    'discord_set_german'           = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'shortcuts'; WEBOX_LANG = 'de' }
    # My Account and Profiles (the profile form with its preview; with a changed name, the unsaved-changes bar).
    'night_chat_set_account'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'account' }
    'night_chat_set_profiles'      = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'profiles' }
    'night_chat_set_profiles_edit' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'profiles'; WEBOX_SHOT_PROFILE_NAME = 'Alex M.' }
    'discord_set_account'          = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'account' }
    'discord_set_profiles'         = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'profiles' }
    'discord_set_profiles_edit'    = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'profiles'; WEBOX_SHOT_PROFILE_NAME = 'Alex M.' }
    # Customize the interface: rows of bare check boxes beside the tabs' icons, in both chat themes.
    'night_chat_set_customize'     = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SETTINGS = 'customize' }
    'discord_set_customize'        = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'customize' }
    'night_chat_contacts'   = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_TAB = 'contacts' }
    'discord_contacts'      = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_TAB = 'contacts' }
    'night_chat_team'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_TEAM = '0' }
    'night_chat_team_pic'   = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_TEAM_PIC = '1' }
    # A chat plugin's own space (a made-up plugin with Teams-like chats, its icon in the rail / server bar), and its chats listed
    # with the Webex spaces instead.
    'chat_space'            = @{ WEBOX_SHOT_CHATS = 'own' }
    'chat_mixed'            = @{ WEBOX_SHOT_CHATS = 'mixed' }
    'night_chat_chat_space' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_CHATS = 'own' }
    'discord_team_pic'      = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_TEAM_PIC = '1'; WEBOX_SHOT_TEAM = '0' }
    'night_chat_reactions'  = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_POINTER = '1186,400'; WEBOX_SHOT_WHEEL = '40-59:75' }
    'night_chat_emoji'      = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_GIF = 'emoji' }
    'night_chat_gif'        = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_GIF = '1' }
    'night_chat_gif_extras' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_GIF = 'home-favs'; WEBOX_SHOT_GIF_EXTRAS = '1' }
    'night_chat_gif_search' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_GIF = 'search' }
    'night_chat_react_picker' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_POINTER = '700,444'; WEBOX_SHOT_REACT_PICKER = '1' }
    # System rows in the chat-app look (calls, missed call, add / remove / join, rename, the space's start), one hovered (WebCord keeps its dark palette, so no light scene).
    'night_chat_system'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's8' }
    'night_chat_system_hover' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's8'; WEBOX_SHOT_POINTER = '900,420' }
    'discord_system'          = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's8' }
    # Scrolled up to the run of consecutive system rows (they stack without a group gap).
    'night_chat_system_run'   = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's8'; WEBOX_SHOT_POINTER = '900,300'; WEBOX_SHOT_WHEEL = '40-43:75' }
    # The floating hover toolbar (recent reactions, add reaction, reply, forward, more; Edit on my own) on someone else's
    # message and on mine, whose header shows my name.
    'night_chat_bar_other'    = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_HOVER_MSG = '9' }
    'night_chat_bar_own'      = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_HOVER_MSG = '7' }
    'discord_bar_other'       = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_HOVER_MSG = '9' }
    'discord_bar_own'         = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_HOVER_MSG = '7' }
    # WebCord's call inside the conversation (made-up call, nothing is called): a 1:1 audio call, a group call of three, a video
    # call, and the voice panel over the self panel while another conversation is open.
    'night_chat_call'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_CALL = 'connected'; WEBOX_SHOT_CALL_IN = 's2'; WEBOX_SHOT_OPEN = 's2' }
    'night_chat_call_group' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_CALL = 'connected'; WEBOX_SHOT_CALL_IN = 's6'; WEBOX_SHOT_OPEN = 's6'; WEBOX_SHOT_CALL_PEOPLE = '1' }
    'night_chat_call_video' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_CALL = 'connected'; WEBOX_SHOT_CALL_IN = 's2'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_CALL_VIDEO = '1' }
    'night_chat_call_voice' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_CALL = 'connected'; WEBOX_SHOT_CALL_IN = 's2'; WEBOX_SHOT_OPEN = 's3' }
    # The inline DM call in Discord's look (black stage, round avatars, the grouped control bar), connecting and connected,
    # in both chat themes.
    'night_chat_call_connecting' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_CALL = 'connecting'; WEBOX_SHOT_CALL_IN = 's2'; WEBOX_SHOT_OPEN = 's2' }
    'discord_call'               = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_CALL = 'connected'; WEBOX_SHOT_CALL_IN = 's2'; WEBOX_SHOT_OPEN = 's2' }
    'discord_call_connecting'    = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_CALL = 'connecting'; WEBOX_SHOT_CALL_IN = 's2'; WEBOX_SHOT_OPEN = 's2' }
    # Dialogs in the footer look of both chat themes (WebCord, and Discord without its downloaded font): a confirmation with a
    # destructive action and a text-input dialog.
    'night_chat_dialog_confirm' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's6'; WEBOX_SHOT_DIALOG = 'leave' }
    'night_chat_dialog_input'   = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's6'; WEBOX_SHOT_DIALOG = 'rename' }
    'discord_dialog_confirm'    = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's6'; WEBOX_SHOT_DIALOG = 'leave' }
    'discord_dialog_input'      = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's6'; WEBOX_SHOT_DIALOG = 'rename' }
    # A closed conversation and an announcement space: the composer's box with the notice muted inside.
    'night_chat_closed'         = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's14' }
    'night_chat_announcement'   = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's15' }
    'discord_closed'            = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's14' }
    # The flat popups of both chat themes: a person's popout (opened without a click: beside the window's centre), a message's
    # right-click menu, and the tooltip of the self panel's settings button.
    'night_chat_user_popout'    = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_CARD = '1' }
    'discord_user_popout'       = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_CARD = '1' }
    # Your own popout from the self panel (Sign out and Quit with their own icons).
    'discord_self_popout'       = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_MENU = 'status' }
    'night_chat_ctx_menu'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_CTX = '4' }
    'discord_ctx_menu'          = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_CTX = '4' }
    'night_chat_tooltip'        = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_POINTER = '342,683' }
    'discord_tooltip'           = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_POINTER = '342,683' }
    'night_chat_dropdown'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_MENU = 'dropdown' }
    # The self panel muted and deafened (red slashed icons), and the title bar's window buttons hovered at 100 and 150 %.
    # The message menu of an own message (quick reactions, Discord's groups, Delete in red).
    'discord_msg_menu_own'      = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_CTX = '2' }
    'night_chat_msg_menu_own'   = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_CTX = '2' }
    'discord_muted'             = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_VOICE = 'muted' }
    'night_chat_deafened'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_VOICE = 'deafened' }
    'discord_titlebar_hover'    = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_POINTER = '1131,16' }
    'night_chat_titlebar_150'   = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_ZOOM = '1.5'; WEBOX_SHOT_POINTER = '731,10' }
    # The self panel across the server bar and the list (cover picture behind it), its microphone menu with the device list,
    # and its speaker menu with the volume.
    'discord_self_panel'        = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's2' }
    'night_chat_audio_in'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_MENU = 'audio-in-dev' }
    'discord_audio_out'         = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_MENU = 'audio-out' }
    # Discord's message search (conversation variant search: side): the header's box in use with its popover (search options
    # and two made-up recent searches; people for "from:"), and the results panel beside the chat.
    'night_chat_search_popover' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_CHAT_SEARCH = '1' }
    'night_chat_search_from'    = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_CHAT_SEARCH = 'from: ' }
    'night_chat_search_results' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_CHAT_SEARCH = 'the'; WEBOX_SHOT_CHAT_SEARCH_RUN = '1' }
    'discord_search_results'    = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_CHAT_SEARCH = 'what'; WEBOX_SHOT_CHAT_SEARCH_RUN = '1' }
    # Discord's Quick Switcher (header variant search: switcher) over the dimmed window: the recent conversations without text,
    # the matching conversations and people with "jo".
    'night_chat_switcher'       = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_SEARCH = '1' }
    'discord_switcher'          = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_SEARCH = 'jo' }
    # "Select Friends" under the + next to "Direct messages": one person chosen (a DM), three (a group with its name field and
    # "Make public"); and the server bar's "Create a space" dialog.
    'night_chat_select_friends_1' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SELECT_FRIENDS = '1' }
    'night_chat_select_friends_3' = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_SELECT_FRIENDS = '3' }
    'discord_select_friends_1'    = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SELECT_FRIENDS = '1' }
    'discord_select_friends_3'    = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SELECT_FRIENDS = '3' }
    'discord_create_server'       = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_CREATE_SERVER = '1' }
    # Discord's member list beside a group space (conversation variant member_list: side), made-up members: moderators, online
    # people with a status message, in a meeting and in a call, a bot and an external guest, people offline; WebCord with 12
    # members (no search field), Discord with 24 (the search field shows).
    'night_chat_member_list'    = @{ WEBOX_SHOT_NIGHT = '1'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_MEMBER_LIST = '12' }
    'discord_member_list'       = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_MEMBER_LIST = '24' }
}
# The Discord theme's colour schemes with a hand-made schemes file (tests/fixtures/discord/schemes.json; no Discord data):
# a standard light scheme, a dark and a light gradient scheme, and the picker on the Appearance page.
$SchemeFixture = Join-Path $PSScriptRoot '../tests/fixtures/discord/schemes.json'
$Scenes['discord_scheme_light'] = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_DISCORD_SCHEMES = $SchemeFixture; WEBOX_SHOT_DISCORD_SCHEME = 'light' }
$Scenes['discord_scheme_gradient'] = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's1'; WEBOX_SHOT_DISCORD_SCHEMES = $SchemeFixture; WEBOX_SHOT_DISCORD_SCHEME = 'test_ember' }
$Scenes['discord_scheme_gradient_light'] = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_OPEN = 's2'; WEBOX_SHOT_DISCORD_SCHEMES = $SchemeFixture; WEBOX_SHOT_DISCORD_SCHEME = 'test_meadow' }
$Scenes['discord_scheme_picker'] = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'appearance'; WEBOX_SHOT_DISCORD_SCHEMES = $SchemeFixture; WEBOX_SHOT_DISCORD_SCHEME = 'test_tide' }
# Discord's app-icon picker with four made-up icons (ui/settings/themes_page.rs), the second chosen.
$Scenes['discord_app_icon_picker'] = @{ WEBOX_SHOT_NIGHT = 'discord'; WEBOX_SHOT_SETTINGS = 'appearance'; WEBOX_SHOT_DISCORD_SCHEMES = $SchemeFixture; WEBOX_SHOT_DISCORD_APP_ICON = '1' }

# Scenes that follow the wall clock (call history times "now - n minutes", the moving camera test pattern, the sample
# meetings at fixed times of today, which turn "running" or "over" as the day goes on): rendered and compared only with
# -All, since two runs a minute apart can differ.
$Clock = @('page_calls', 'page_calls_dial', 'page_voicemail', 'set_video', 'page_meetings')
$Scenes['page_calls'] = @{ WEBOX_SHOT_TAB = 'calls' }
$Scenes['page_calls_dial'] = @{ WEBOX_SHOT_TAB = 'calls'; WEBOX_SHOT_DIAL = '1' }
$Scenes['page_voicemail'] = @{ WEBOX_SHOT_TAB = 'voicemail' }
$Scenes['set_video'] = @{ WEBOX_SHOT_SETTINGS = 'video' }
function Selected { $Scenes.Keys | Where-Object { $_ -match $Only -and ($All -or $Clock -notcontains $_) } }

if ($List) { Selected; exit 0 }

function Render([string]$exe, [string]$out) {
    $exe = (Resolve-Path $exe).Path
    New-Item -ItemType Directory -Force $out | Out-Null
    $out = (Resolve-Path $out).Path
    $ext = if ($IsWindows) { 'dll' } elseif ($IsMacOS) { 'dylib' } else { 'so' }
    $pride = Join-Path (Split-Path $exe) $(if ($IsWindows) { "collabhost_pride_theme.$ext" } else { "libcollabhost_pride_theme.$ext" })
    $scratch = Join-Path ([IO.Path]::GetTempPath()) "webox-parity-$PID"
    $names = @(Selected)
    $todo = $names | ForEach-Object { [pscustomobject]@{ Name = $_; Env = $Scenes[$_] } }
    $todo | ForEach-Object -ThrottleLimit $Jobs -Parallel {
        $s = $_; $exe = $using:exe; $out = $using:out; $pride = $using:pride
        $cfg = Join-Path $using:scratch $s.Name
        Remove-Item -Recurse -Force $cfg -ErrorAction SilentlyContinue
        $app = Join-Path $cfg 'WebOx'
        New-Item -ItemType Directory -Force (Join-Path $app 'plugins'), (Join-Path $app 'plugin-settings') | Out-Null
        $envs = @{ APPDATA = $cfg; LOCALAPPDATA = $cfg; XDG_CONFIG_HOME = $cfg; XDG_DATA_HOME = $cfg; XDG_CACHE_HOME = $cfg; HOME = $cfg
                   WEBOX_LANG = 'en'; WEBOX_NO_UPDATE_CHECK = '1' }
        foreach ($k in $s.Env.Keys) { if ($k -ne 'PRIDE') { $envs[$k] = $s.Env[$k] } }
        if ($s.Env.PRIDE) {
            if (-not (Test-Path $pride)) { Write-Warning "$($s.Name): $pride missing, skipped"; return }
            # The config folder on Linux / macOS is <XDG_CONFIG_HOME or ~/.config>/webox; both spellings get the plugin.
            foreach ($d in @($app, (Join-Path $cfg 'webox'))) {
                New-Item -ItemType Directory -Force (Join-Path $d 'plugins'), (Join-Path $d 'plugin-settings') | Out-Null
                Copy-Item $pride (Join-Path $d 'plugins')
                '{"collabhost_pride_theme": true}' | Set-Content (Join-Path $d 'plugins.json')
                "{`"values`": {`"flag`": `"$($s.Env.PRIDE)`"}}" | Set-Content (Join-Path $d 'plugin-settings/collabhost_pride_theme.json')
            }
        }
        $psi = [Diagnostics.ProcessStartInfo]::new($exe)
        foreach ($a in '--sample', '--screenshot', (Join-Path $out "$($s.Name).png")) { $psi.ArgumentList.Add($a) }
        foreach ($k in $envs.Keys) { $psi.Environment[$k] = $envs[$k] }
        $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true
        # A run that leaves no picture (e.g. the X server refused the connection at start) is tried once more; a picture,
        # once written, is never replaced, so this cannot hide a difference.
        foreach ($try in 1, 2) {
            $p = [Diagnostics.Process]::Start($psi)
            $p.StandardOutput.ReadToEndAsync() | Out-Null; $err = $p.StandardError.ReadToEndAsync()
            if (-not $p.WaitForExit(180000)) { $p.Kill(); Write-Warning "$($s.Name): timed out" }
            if (Test-Path (Join-Path $out "$($s.Name).png")) { break }
            Write-Warning "$($s.Name): no picture (exit $($p.ExitCode), try $try)"
            ($err.Result -split "`n" | Select-Object -Last 5) | ForEach-Object { Write-Host "    $_" }
        }
        Remove-Item -Recurse -Force $cfg -ErrorAction SilentlyContinue
    }
    Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
    Write-Host "rendered $($names.Count) scenes into $out"
}

function Compare-Dirs([string]$base, [string]$cur, [string]$diff) {
    # System.Drawing decodes the pictures on Windows. Elsewhere the PNG bytes are compared: the same encoder writes both sides,
    # so equal pixels give equal files.
    if ($IsWindows) { Add-Type -AssemblyName System.Drawing }
    if ($diff) { New-Item -ItemType Directory -Force $diff | Out-Null }
    $bad = 0
    $names = @(Selected)
    foreach ($n in $names) {
        $a = Join-Path $base "$n.png"; $b = Join-Path $cur "$n.png"
        if (-not (Test-Path $a) -and -not (Test-Path $b)) { continue }
        if (-not (Test-Path $a) -or -not (Test-Path $b)) { Write-Host "MISSING  $n"; $bad++; continue }
        if ((Get-FileHash $a).Hash -eq (Get-FileHash $b).Hash) { continue }
        if (-not $IsWindows) { Write-Host "DIFFERS  $n"; if ($diff) { Copy-Item $a (Join-Path $diff "$n.base.png"); Copy-Item $b (Join-Path $diff "$n.head.png") }; $bad++; continue }
        $r = Compare-Png $a $b $(if ($diff) { Join-Path $diff "$n.diff.png" })
        if ($r -ne 0) { Write-Host ("DIFFERS  {0}: {1} pixels" -f $n, $r); $bad++ }
    }
    if ($bad -eq 0) { Write-Host "parity: $($names.Count) scenes identical" } else { Write-Host "parity: $bad of $($names.Count) scenes differ" }
    return $bad
}

# Number of differing pixels (-1 for a size change); writes the diff picture when asked.
function Compare-Png([string]$a, [string]$b, [string]$diffPath) {
    $ia = [Drawing.Bitmap]::new($a); $ib = [Drawing.Bitmap]::new($b)
    try {
        if ($ia.Width -ne $ib.Width -or $ia.Height -ne $ib.Height) { return -1 }
        $pa = Get-Pixels $ia; $pb = Get-Pixels $ib
        if ([Linq.Enumerable]::SequenceEqual($pa, $pb)) { return 0 }
        $count = 0
        $out = [byte[]]::new($pa.Length)
        for ($i = 0; $i -lt $pa.Length; $i += 4) {
            if ($pa[$i] -ne $pb[$i] -or $pa[$i + 1] -ne $pb[$i + 1] -or $pa[$i + 2] -ne $pb[$i + 2] -or $pa[$i + 3] -ne $pb[$i + 3]) {
                $count++; $out[$i] = 0; $out[$i + 1] = 0; $out[$i + 2] = 255
            } else {
                $out[$i] = [byte]($pa[$i] / 4); $out[$i + 1] = [byte]($pa[$i + 1] / 4); $out[$i + 2] = [byte]($pa[$i + 2] / 4)
            }
            $out[$i + 3] = 255
        }
        if ($diffPath) {
            $d = [Drawing.Bitmap]::new($ia.Width, $ia.Height, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
            $bd = $d.LockBits([Drawing.Rectangle]::new(0, 0, $d.Width, $d.Height), 'WriteOnly', $d.PixelFormat)
            [Runtime.InteropServices.Marshal]::Copy($out, 0, $bd.Scan0, $out.Length); $d.UnlockBits($bd)
            $d.Save($diffPath); $d.Dispose()
        }
        return $count
    } finally { $ia.Dispose(); $ib.Dispose() }
}

function Get-Pixels([Drawing.Bitmap]$bmp) {
    $bd = $bmp.LockBits([Drawing.Rectangle]::new(0, 0, $bmp.Width, $bmp.Height), 'ReadOnly', [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    try { $buf = [byte[]]::new($bd.Stride * $bmp.Height); [Runtime.InteropServices.Marshal]::Copy($bd.Scan0, $buf, 0, $buf.Length); return , $buf }
    finally { $bmp.UnlockBits($bd) }
}

if ($Baseline -and $Current) { exit (Compare-Dirs $Baseline $Current $Diff) }
if ($BaseExe -and $Exe -and $Out) {
    Render $BaseExe (Join-Path $Out 'base')
    Render $Exe (Join-Path $Out 'head')
    exit (Compare-Dirs (Join-Path $Out 'base') (Join-Path $Out 'head') $(if ($Diff) { $Diff } else { Join-Path $Out 'diff' }))
}
if ($Exe -and $Out) { Render $Exe $Out; exit 0 }
Write-Host 'usage: parity.ps1 -Exe <exe> -Out <dir> | -Baseline <dir> -Current <dir> [-Diff <dir>] | -BaseExe <exe> -Exe <exe> -Out <dir>'
exit 2
