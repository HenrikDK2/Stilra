//! Hidden benchmark and allocation-test fixtures for `stilra-panel`.

use crate::{
    content::Content,
    dashboard::{
        calendar::{self, Calendar},
        drawer::{self, Layout, Tiles, View},
        paint::{self, Marks},
    },
    render::damage,
    zerotier::input::{Page, View as ZtView},
};
use panel_system::{
    Date,
    battery::Battery,
    zerotier::{Device, Health, Name, Network, Peer, Peers, Presence, Snapshot, Source, Via},
};
use stilra_ui::{Damage, Painter, Rect, Scale, Shapes, Text, Theme, Widgets};

pub struct DamageBench {
    clips: [Rect; 24],
    damage: Damage,
}

impl Default for DamageBench {
    fn default() -> Self {
        let clips = std::array::from_fn(|i| {
            let gap = if i % 4 == 3 { 8 } else { 0 };
            Rect::new(0, (i as i32) * 32 + gap, 72, 34)
        });
        Self {
            clips,
            damage: Damage::default(),
        }
    }
}

impl DamageBench {
    pub fn step(&mut self) -> usize {
        self.damage = Damage::default();
        let mut painted = 0usize;
        damage::repaint(
            &mut self.damage,
            None,
            None,
            damage::widget_clips(self.clips.iter().copied()),
            |rect| {
                painted += (rect.width * rect.height) as usize;
            },
        );
        painted + self.damage.rects().len()
    }
}

pub struct DashboardBench {
    content: Content,
    shapes: Shapes,
    pixels: Vec<u32>,
    layout: Layout,
    marks: Marks,
    calendar: Calendar,
    cal_pixels: Vec<u32>,
}

impl DashboardBench {
    pub fn new() -> Self {
        let content = Content::isolated_bench().expect("isolated bench content");
        let tiles = Tiles::all();
        let layout = Layout::new(1080, &tiles, true, None);
        let marks = Marks {
            pointer: Default::default(),
            title: 0.,
            active: [0.; drawer::CONTROLS.len()],
            keyboard: Default::default(),
            playback: Default::default(),
            sample: 0,
            track: Default::default(),
            focus: None,
            open: None,
            battery: Some(Battery {
                percent: 78.0,
                charging: true,
                external_power: Some(true),
                full: false,
                low: false,
                time_to_empty: None,
                time_to_full: Some(3600),
            }),
            usage: Some(panel_dashboard::ResourceUsage {
                cpu: Some(34),
                ram: Some(61),
            }),
            actions: drawer::Header {
                lock: true,
                power: true,
            },
        };
        let mut calendar = Calendar::new(Date {
            year: 2026,
            month: 12,
            day: 31,
        });
        calendar.week_numbers = true;
        let width = layout.glass.right() + 16;
        let height = layout.glass.bottom() + 16;
        let (cw, ch) = calendar::SIZE;
        Self {
            content,
            shapes: Shapes::default(),
            pixels: vec![0; (width * height) as usize],
            layout,
            marks,
            calendar,
            cal_pixels: vec![0; ((cw + 32) * (ch + 32)) as usize],
        }
    }

    pub fn layout_and_hit(&self) -> usize {
        let tiles = Tiles::all();
        let layout = Layout::new(1080, &tiles, true, None);
        let mut hits = 0usize;
        for rect in layout.controls {
            let (cx, cy) = rect.center();
            if layout.hit(cx, cy).is_some() {
                hits += 1;
            }
        }
        hits
    }

    pub fn paint_drawer(&mut self) -> u32 {
        let w = self.layout.glass.right() + 16;
        let h = self.layout.glass.bottom() + 16;
        let mut painter = Painter::new(&mut self.pixels, (w, h), 1, &mut self.shapes);
        paint::drawer(
            &mut painter,
            &mut self.content,
            self.layout,
            self.marks,
            (View::Dashboard, self.layout.glass),
        );
        self.pixels[0]
    }

    pub fn paint_calendar(&mut self) -> u32 {
        let (cw, ch) = calendar::SIZE;
        let w = cw + 32;
        let h = ch + 32;
        let body = Rect::new(16, 16, cw, ch);
        let mut painter = Painter::new(&mut self.cal_pixels, (w, h), 1, &mut self.shapes);
        paint::calendar_popup(
            &mut painter,
            &mut self.content,
            &self.calendar,
            (body, body),
            0,
        );
        self.cal_pixels[0]
    }
}

impl Default for DashboardBench {
    fn default() -> Self {
        Self::new()
    }
}

pub struct ZeroTierBench {
    view_members: ZtView,
    view_peers: ZtView,
    data_members: Snapshot,
    data_peers: Snapshot,
    text: Text,
    theme: Theme,
    shapes: Shapes,
    pixels: Vec<u32>,
    area: Rect,
}

impl ZeroTierBench {
    pub fn new() -> Self {
        let net_id = "8056c2e21c000001".to_owned();
        let devices: Vec<Device> = (0..16)
            .map(|i| Device {
                id: format!("{i:010x}"),
                name: format!("workstation-{i}"),
                addresses: vec![format!("10.42.0.{}", i + 1)],
                ..Device::default()
            })
            .collect();
        let peers: Vec<Peer> = (0..16)
            .map(|i| Peer {
                id: format!("{i:010x}"),
                name: Name {
                    text: format!("node-{i}"),
                    source: Source::Nickname,
                },
                discovered: Name {
                    text: format!("host-{i}"),
                    source: Source::Announced(Via::NetBios),
                },
                addresses: vec![format!("10.42.1.{}", i + 1)],
                presence: Presence::Online,
                latency_ms: Some(12),
                reach: None,
            })
            .collect();
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(1_700_000_000);
        let base_net = Network {
            id: net_id.clone(),
            name: "Office".into(),
            status: "OK".into(),
            connected: true,
            addresses: vec!["10.42.0.10".into()],
            ..Network::default()
        };
        let mut net_members = base_net.clone();
        net_members.devices = Some(devices);
        net_members.members_updated_at = Some(now_secs.saturating_sub(180));
        let mut net_peers = base_net;
        net_peers.peers = Some(Peers {
            list: peers,
            metrics: true,
        });

        let data_members = Snapshot {
            visible: true,
            health: Health::Online,
            device_id: Some("1234abcdef".into()),
            networks: vec![net_members],
            ..Snapshot::default()
        };
        let data_peers = Snapshot {
            visible: true,
            health: Health::Online,
            device_id: Some("1234abcdef".into()),
            networks: vec![net_peers],
            ..Snapshot::default()
        };
        let mut view_members = ZtView::default();
        view_members.page = Page::Details(net_id.clone(), None);
        let mut view_peers = ZtView::default();
        view_peers.page = Page::Details(net_id, None);
        let area = Rect::new(0, 0, 388, 420);
        Self {
            view_members,
            view_peers,
            data_members,
            data_peers,
            text: Text::hermetic(),
            theme: Theme::default(),
            shapes: Shapes::default(),
            pixels: vec![0; (area.width * area.height) as usize],
            area,
        }
    }

    pub fn lookup_and_height(&self) -> i32 {
        self.view_members.reserved_height(&self.data_members)
            + self.view_members.height(&self.data_members)
            + self.view_peers.reserved_height(&self.data_peers)
            + self.view_peers.height(&self.data_peers)
    }

    pub fn paint_members(&mut self) -> u32 {
        let area = self.area;
        let view = &mut self.view_members;
        let data = &self.data_members;
        Widgets::new(&mut self.text, &self.theme, &mut self.shapes).draw(
            &mut self.pixels,
            area,
            Scale::ONE,
            |b| view.paint(b, area, area, data),
        );
        self.pixels[0]
    }

    pub fn paint_peers(&mut self) -> u32 {
        let area = self.area;
        let view = &mut self.view_peers;
        let data = &self.data_peers;
        Widgets::new(&mut self.text, &self.theme, &mut self.shapes).draw(
            &mut self.pixels,
            area,
            Scale::ONE,
            |b| view.paint(b, area, area, data),
        );
        self.pixels[0]
    }
}

impl Default for ZeroTierBench {
    fn default() -> Self {
        Self::new()
    }
}
