// SPDX-License-Identifier: GPL-3.0-or-later
//! The island: a liquid overlay at the top of the screen holding the shelf.

pub mod goo;
pub mod motion;
pub mod presence;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ComponentHandle, Image, VecModel};
use zeta_shelf::Item;

use goo::Goo;

/// One shelf item as the island shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileView {
    pub id: u64,
    pub name: String,
    /// Upper-case extension for the badge, e.g. "PDF"; "FILE" when there is none.
    pub ext: String,
    /// Set for image files the island can show as a thumbnail.
    pub image: Option<PathBuf>,
}

const IMAGE_EXTS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "svg"];

pub fn tiles(items: &[Item]) -> Vec<TileView> {
    items
        .iter()
        .map(|item| {
            let name = item
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| item.path.display().to_string());
            let ext = item
                .path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            TileView {
                id: item.id,
                name,
                image: IMAGE_EXTS
                    .contains(&ext.as_str())
                    .then(|| item.path.clone()),
                ext: if ext.is_empty() {
                    "FILE".into()
                } else {
                    ext.to_uppercase()
                },
            }
        })
        .collect()
}

/// Logical height of the open panel.
pub fn open_height(count: usize) -> f32 {
    if count == 0 { 104.0 } else { 152.0 }
}

/// The island window.
pub struct IslandUi {
    window: crate::Island,
}

impl IslandUi {
    pub fn new() -> Result<Self, slint::PlatformError> {
        Ok(Self {
            window: crate::Island::new()?,
        })
    }

    pub fn window(&self) -> &slint::Window {
        self.window.window()
    }

    /// Draw the shape and move the content to follow it.
    pub fn set_frame(&self, goo: &Goo) {
        let scale = self.window().scale_factor();
        let width = (goo::WIDTH * scale).round() as u32;
        let height = (goo::HEIGHT * scale).round() as u32;
        let w = &self.window;
        w.set_blob(Image::from_rgba8_premultiplied(
            goo.render(scale, width, height),
        ));
        let (x, y, pill_w, pill_h) = goo.pill();
        let shape = goo.shape();
        w.set_pill_x(x);
        w.set_pill_y(y);
        w.set_pill_w(pill_w);
        w.set_pill_h(pill_h);
        w.set_drop_y(shape.drop_y);
        w.set_drop_r(shape.drop_r.max(0.0));
        w.set_content(shape.content.clamp(0.0, 1.0));
    }

    /// `thumb` loads an image file's thumbnail; it is only asked for images.
    pub fn set_tiles(&self, tiles: &[TileView], thumb: impl Fn(&Path) -> Option<Image>) {
        let rows: Vec<crate::ShelfTileData> = tiles
            .iter()
            .map(|tile| {
                let picture = tile.image.as_deref().and_then(&thumb);
                crate::ShelfTileData {
                    id: i32::try_from(tile.id).unwrap_or(i32::MAX),
                    name: tile.name.as_str().into(),
                    ext: tile.ext.as_str().into(),
                    has_thumb: picture.is_some(),
                    thumb: picture.unwrap_or_default(),
                }
            })
            .collect();
        self.window.set_count(rows.len() as i32);
        self.window.set_tiles(Rc::new(VecModel::from(rows)).into());
    }

    pub fn on_remove(&self, f: impl Fn(u64) + 'static) {
        self.window.on_remove(move |id| f(id as u64));
    }

    pub fn on_clear(&self, f: impl Fn() + 'static) {
        self.window.on_clear(f);
    }

    /// `None` drags every item.
    pub fn on_drag_out(&self, f: impl Fn(Option<u64>) + 'static) {
        self.window.on_drag_out(move |id| f(u64::try_from(id).ok()));
    }

    pub fn on_open_item(&self, f: impl Fn(u64) + 'static) {
        self.window.on_open_item(move |id| f(id as u64));
    }

    #[cfg(test)]
    fn component(&self) -> &crate::Island {
        &self.window
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn item(id: u64, path: &str) -> Item {
        Item {
            id,
            path: PathBuf::from(path),
            added: 0,
        }
    }

    #[test]
    fn tiles_name_files_and_spot_images() {
        let views = tiles(&[
            item(3, r"D:\Work\Shot 1.PNG"),
            item(2, r"D:\Work\report.pdf"),
            item(1, r"D:\Work\Makefile"),
        ]);
        assert_eq!(views[0].name, "Shot 1.PNG");
        assert_eq!(views[0].ext, "PNG");
        assert_eq!(views[0].image, Some(PathBuf::from(r"D:\Work\Shot 1.PNG")));
        assert_eq!(
            (views[1].ext.as_str(), views[1].image.is_none()),
            ("PDF", true)
        );
        assert_eq!((views[2].id, views[2].ext.as_str()), (1, "FILE"));
    }

    #[test]
    fn an_empty_shelf_opens_shorter() {
        assert!(open_height(0) < open_height(1));
        assert_eq!(open_height(1), open_height(30));
    }

    #[test]
    fn the_window_follows_the_shape_and_maps_clicks_to_items() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = IslandUi::new().expect("island");
        let mut shape = Goo::new(goo::Pose::Open { height: 150.0 });
        shape.snap();
        ui.set_frame(&shape);
        let island = ui.component();
        assert_eq!(island.get_pill_w(), 520.0);
        assert_eq!(island.get_pill_h(), 150.0);
        assert!((island.get_content() - 1.0).abs() < 1e-3);

        let views = tiles(&[item(7, r"C:\a.txt"), item(5, r"C:\b.txt")]);
        let thumbs = Cell::new(0);
        ui.set_tiles(&views, |_| {
            thumbs.set(thumbs.get() + 1);
            None
        });
        assert_eq!(thumbs.get(), 0, "only images ask for thumbnails");
        assert_eq!(island.get_count(), 2);

        let removed = Rc::new(Cell::new(0));
        let seen = removed.clone();
        ui.on_remove(move |id| seen.set(id));
        island.invoke_remove(5);
        assert_eq!(removed.get(), 5);

        let dragged = Rc::new(Cell::new(Some(0)));
        let seen = dragged.clone();
        ui.on_drag_out(move |id| seen.set(id));
        island.invoke_drag_out(-1);
        assert_eq!(dragged.get(), None);
        island.invoke_drag_out(7);
        assert_eq!(dragged.get(), Some(7));
    }

    #[test]
    fn the_remove_button_stays_under_the_pointer_and_removes_that_file() {
        use slint::platform::{PointerEventButton, WindowEvent};
        i_slint_backend_testing::init_no_event_loop();
        let ui = IslandUi::new().expect("island");
        let mut shape = Goo::new(goo::Pose::Open { height: 152.0 });
        shape.snap();
        ui.set_frame(&shape);
        ui.set_tiles(&tiles(&[item(7, "a.txt"), item(5, "b.txt")]), |_| None);
        let removed = Rc::new(Cell::new(0));
        let seen = removed.clone();
        ui.on_remove(move |id| seen.set(id));

        // First tile: panel at (40, 6), shelf row at +12/+46, x button at the
        // tile's top right corner.
        let window = ui.window();
        let at = |x: f32, y: f32| slint::LogicalPosition::new(x, y);
        window.dispatch_event(WindowEvent::PointerMoved {
            position: at(90.0, 100.0),
        });
        window.dispatch_event(WindowEvent::PointerMoved {
            position: at(116.0, 64.0),
        });
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed {
            position: at(116.0, 64.0),
            button,
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: at(116.0, 64.0),
            button,
        });
        assert_eq!(removed.get(), 7);
    }

    #[test]
    fn clear_clears_on_a_click() {
        use slint::platform::{PointerEventButton, WindowEvent};
        i_slint_backend_testing::init_no_event_loop();
        let ui = IslandUi::new().expect("island");
        let mut shape = Goo::new(goo::Pose::Open { height: 152.0 });
        shape.snap();
        ui.set_frame(&shape);
        ui.set_tiles(&tiles(&[item(7, "a.txt")]), |_| None);
        let cleared = Rc::new(Cell::new(false));
        let seen = cleared.clone();
        ui.on_clear(move || seen.set(true));
        let window = ui.window();
        // The header row ends 20px inside the panel's right edge (40 + 520).
        let at = slint::LogicalPosition::new(530.0, 33.0);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerMoved { position: at });
        window.dispatch_event(WindowEvent::PointerPressed {
            position: at,
            button,
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: at,
            button,
        });
        assert!(cleared.get());
    }
}
