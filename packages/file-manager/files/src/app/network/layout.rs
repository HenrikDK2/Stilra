use stilra_app::ui::{Rect, widgets::Modal};

pub(super) const PITCH: i32 = 44;

pub(super) struct Geometry {
    pub modal: Modal,
    pub address: Rect,
    pub back: Rect,
    pub refresh: Rect,
    pub notice: Rect,
    pub list: Rect,
    pub rows: usize,
    pub actions: [Rect; 2],
}

impl Geometry {
    pub fn new(area: Rect) -> Self {
        let height = (area.height - 32).clamp(1, 520);
        let modal = Modal::at(Modal::centered(area, 480, height), 1);
        let content = modal.content();
        let address = Rect::new(content.x, content.y, content.width, 56);
        let back = Rect::new(content.x, address.bottom() + 8, 88, 32);
        let refresh = Rect::new(back.right() + 8, back.y, 88, back.height);
        let notice = Rect::new(content.x, back.bottom() + 8, content.width, 40);
        let top = notice.bottom() + 8;
        let rows = ((content.bottom() - top).max(PITCH) / PITCH) as usize;
        let list = Rect::new(content.x, top, content.width, rows as i32 * PITCH);

        Self {
            modal,
            address,
            back,
            refresh,
            notice,
            list,
            rows,
            actions: modal.buttons(),
        }
    }

    pub fn row(&self, top: i32) -> Rect {
        Rect::new(self.list.x, self.list.y + top, self.list.width, PITCH - 4)
    }

    pub fn auth_notice(&self) -> Rect {
        let content = self.modal.content();

        Rect::new(content.x, content.y, content.width, 40)
    }

    pub fn auth_row(&self, index: usize) -> Rect {
        let notice = self.auth_notice();

        Rect::new(
            notice.x,
            notice.bottom() + 8 + index as i32 * 60,
            notice.width,
            52,
        )
    }
}
