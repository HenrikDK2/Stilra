//! Turns the model's choice into the outcome the portal receives.
use super::{PickOutcome, host::Host, model::Choice};
use crate::grants::source::{Options, Rect, Selection, Source};

impl Host {
    fn selection(&self, source: Source) -> Selection {
        let settings = self
            .active
            .as_ref()
            .map(|active| active.model.settings.clone())
            .unwrap_or_default();
        let window = matches!(source, Source::Toplevel { .. });
        let size = ["", "native", "half", "1080p"][settings.stream_size];
        let options = Options {
            cursor: settings.hide_cursor.then(|| "hidden".to_owned()),
            resize: (window && settings.resize).then(|| "resize".to_owned()),
            size: (!window && !size.is_empty()).then(|| size.to_owned()),
            fps: super::model::FRAME_RATES[settings.frame_rate],
            switchable: settings.switchable,
        };

        Selection { source, options }
    }

    fn persist(&self) -> u32 {
        self.active
            .as_ref()
            .filter(|active| active.model.context.remember)
            .map_or(0, |active| active.model.remember)
    }

    pub(super) fn chosen(&self) -> PickOutcome {
        let (Some(link), Some(active)) = (&self.link, &self.active) else {
            return PickOutcome::Failed;
        };

        let catalog = &link.state.feed.catalog;

        let source = match &active.model.choice {
            Some(Choice::Window(handle)) => {
                catalog.toplevel(*handle).map(|toplevel| Source::Toplevel {
                    app_id: toplevel.app_id.clone(),
                    title_glob: crate::grants::source::literal_title(&toplevel.title),
                    handle: Some(*handle),
                })
            }
            Some(Choice::Output(name)) => Some(Source::Output { name: name.clone() }),
            Some(Choice::Ultrawide(name, part)) => Some(Source::Ultrawide {
                output: name.clone(),
                part: *part,
            }),
            Some(Choice::Region(source)) => Some(source.clone()),
            None => None,
        };

        match source {
            Some(source) => PickOutcome::Chosen {
                selection: self.selection(source),
                persist: self.persist(),
            },
            None => PickOutcome::Failed,
        }
    }

    pub(super) fn region_chosen(&self) -> PickOutcome {
        let Some(region) = self
            .active
            .as_ref()
            .and_then(|active| active.region.as_ref())
        else {
            return PickOutcome::Failed;
        };
        let Some(rect) = region.tool.rect() else {
            return PickOutcome::Failed;
        };

        let source = Source::Region {
            output: region.output.clone(),
            rect: Rect {
                x: rect.x,
                y: rect.y,
                width: rect.width as u32,
                height: rect.height as u32,
            },
            pin: None,
        };

        PickOutcome::Chosen {
            selection: self.selection(source),
            persist: self.persist(),
        }
    }
}
