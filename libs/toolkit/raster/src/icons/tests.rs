use super::{IconKind::*, *};

/// Every variant; a missing geometry arm panics in `interface::build`.
const ALL: &[IconKind] = &[
    Wifi(3),
    WifiOff,
    Ethernet,
    EthernetOff,
    Vpn,
    Bluetooth,
    VolumeMute,
    VolumeLow,
    VolumeHigh,
    Brightness,
    Bell,
    Battery {
        level: 50,
        charging: true,
    },
    BatteryExternal {
        level: 50,
        charging: false,
    },
    Processor,
    Memory,
    Lock,
    LockOpen,
    Plug,
    Gear,
    Power,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Play,
    Pause,
    Previous,
    Next,
    Moon,
    DoNotDisturb,
    Headphones,
    Speaker,
    Monitor,
    GridLauncher,
    Tile,
    Floating,
    Expand,
    Collapse,
    Check,
    Plus,
    Microphone,
    MicrophoneOff,
    Logout,
    Restart,
    Home,
    Folder,
    File,
    Executable,
    ArchiveFile,
    VideoFile,
    AudioFile,
    ImageFile,
    TextFile,
    Download,
    Picture,
    Trash,
    Drive,
    Search,
    List,
    Minus,
    Close,
    Eject,
    Archive,
    Bookmark,
    Clipboard,
    Copy,
    Cut,
    Edit,
    Keyboard,
    NewFolder,
    NewWindow,
    Pin,
    Properties,
    Run,
    Sort,
    Terminal,
    Window,
    WindowMinimize,
    Pointer,
    Crop,
    Rectangle,
    Ellipse,
    ArrowUpRight,
    Pen,
    Highlighter,
    Text,
    Droplet,
    Pixelate,
    Undo,
    Redo,
    Save,
];

#[test]
fn every_icon_renders_ink() {
    for &kind in ALL {
        let mut pixels = vec![0u32; 32 * 32];
        let mut canvas = Canvas::new(&mut pixels, 32, 32, 32);
        Icon::draw(
            &mut canvas,
            kind,
            Rect::new(0, 0, 32, 32),
            Color(0xffff_ffff),
        );
        assert!(pixels.iter().any(|&pixel| pixel != 0), "{kind:?}");
    }
}

#[test]
fn file_types_differ_from_plain_file() {
    let render = |kind| {
        let mut pixels = vec![0u32; 48 * 48];
        let mut canvas = Canvas::new(&mut pixels, 48, 48, 48);
        Icon::draw(
            &mut canvas,
            kind,
            Rect::new(0, 0, 48, 48),
            Color(0xffff_ffff),
        );
        pixels
    };

    let plain = render(File);

    for kind in [ArchiveFile, VideoFile, AudioFile, ImageFile, TextFile] {
        assert_ne!(render(kind), plain, "{kind:?}");
    }
}
