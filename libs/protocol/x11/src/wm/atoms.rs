/// Declares the `Atoms` struct from `field = "ATOM_NAME"` pairs.
///
/// Example expansion of `atoms! { clipboard = "CLIPBOARD" }`:
///
/// ```ignore
/// pub struct Atoms {
///     pub clipboard: u32,
/// }
///
/// impl Atoms {
///     pub const NAMES: &'static [&'static str] = &["CLIPBOARD"];
///
///     pub fn from_ids(ids: &[u32]) -> Option<Self> {
///         // Fails on a wrong count or an unknown (zero) atom.
///     }
/// }
/// ```
macro_rules! atoms {
    ($($field:ident = $name:literal),+ $(,)?) => {
        /// Interned atom ids. Intern `NAMES` in order, then build with `from_ids`.
        #[derive(Debug)]
        pub struct Atoms {
            $(pub $field: u32),+
        }

        impl Atoms {
            pub const NAMES: &'static [&'static str] = &[$($name),+];

            pub fn from_ids(ids: &[u32]) -> Option<Self> {
                if ids.len() != Self::NAMES.len() || ids.contains(&0) {
                    return None;
                }

                let mut ids = ids.iter();

                Some(Self {
                    $($field: *ids.next()?),+
                })
            }
        }
    };
}

atoms! {
    clipboard = "CLIPBOARD",
    targets = "TARGETS",
    transfer = "_WM_CLIPBOARD_TEXT",
    incr = "INCR",
    dialog = "_NET_WM_WINDOW_TYPE_DIALOG",
    utility = "_NET_WM_WINDOW_TYPE_UTILITY",
    normal = "_NET_WM_WINDOW_TYPE_NORMAL",
    splash = "_NET_WM_WINDOW_TYPE_SPLASH",
    toolbar = "_NET_WM_WINDOW_TYPE_TOOLBAR",
    menu = "_NET_WM_WINDOW_TYPE_MENU",
    dropdown_menu = "_NET_WM_WINDOW_TYPE_DROPDOWN_MENU",
    popup_menu = "_NET_WM_WINDOW_TYPE_POPUP_MENU",
    tooltip = "_NET_WM_WINDOW_TYPE_TOOLTIP",
    combo = "_NET_WM_WINDOW_TYPE_COMBO",
    modal = "_NET_WM_STATE_MODAL",
    wm_selection = "WM_S0",
    manager = "MANAGER",
    check = "_NET_SUPPORTING_WM_CHECK",
    supported = "_NET_SUPPORTED",
    class = "WM_CLASS",
    name = "WM_NAME",
    net_name = "_NET_WM_NAME",
    startup_id = "_NET_STARTUP_ID",
    utf8 = "UTF8_STRING",
    protocols = "WM_PROTOCOLS",
    hints = "WM_HINTS",
    normal_hints = "WM_NORMAL_HINTS",
    size_hints = "WM_SIZE_HINTS",
    transient = "WM_TRANSIENT_FOR",
    window_type = "_NET_WM_WINDOW_TYPE",
    state = "_NET_WM_STATE",
    pid = "_NET_WM_PID",
    motif = "_MOTIF_WM_HINTS",
    delete = "WM_DELETE_WINDOW",
    take_focus = "WM_TAKE_FOCUS",
    active = "_NET_ACTIVE_WINDOW",
    moveresize = "_NET_WM_MOVERESIZE",
    max_horz = "_NET_WM_STATE_MAXIMIZED_HORZ",
    max_vert = "_NET_WM_STATE_MAXIMIZED_VERT",
    fullscreen = "_NET_WM_STATE_FULLSCREEN",
    hidden = "_NET_WM_STATE_HIDDEN",
    wm_state = "WM_STATE",
    change_state = "WM_CHANGE_STATE",
    surface_id = "WL_SURFACE_ID",
    surface_serial = "WL_SURFACE_SERIAL",
    gtk_frame_extents = "_GTK_FRAME_EXTENTS",
    net_frame_extents = "_NET_FRAME_EXTENTS",
    xsettings_selection = "_XSETTINGS_S0",
    xsettings = "_XSETTINGS_SETTINGS",
}

impl Atoms {
    /// Queues intern requests in table order as the iterator is consumed.
    /// Use the index with each reply to fill the slice passed to
    /// [`Self::from_ids`]. The caller owns its reply routing.
    ///
    /// ```
    /// use stilra_x11::{Connection, wm::Atoms};
    ///
    /// fn queue(connection: &mut Connection) -> std::io::Result<Vec<(u16, usize)>> {
    ///     Atoms::intern(connection).collect()
    /// }
    /// ```
    pub fn intern(
        connection: &mut crate::Connection,
    ) -> impl Iterator<Item = std::io::Result<(u16, usize)>> {
        Self::NAMES.iter().enumerate().map(|(index, name)| {
            let sequence = connection.intern_atom(name.as_bytes(), false)?;
            Ok((sequence, index))
        })
    }
}
